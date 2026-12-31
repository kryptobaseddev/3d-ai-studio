//! Follow prints and subtract what they used.
//!
//! - Prints started from this app: we know the grams (slicer) and the slot, so it is automatic.
//! - Prints started elsewhere, from a Bambu-tagged spool: the printer counts down by itself.
//! - Prints started elsewhere, from any other spool: nobody tells us the grams, so we keep a question for the person
//!   instead of guessing.

use crate::{
    Ctx, Fail, Res, no,
    py::{Obj, at, float, int, text, truthy},
    store::{self, now, parse},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// `usage` is [{slot, grams}], one for each color. The app just started this print. The next print seen on that printer
/// should be it.
pub fn expect(ctx: &Ctx, printer: &Value, title: &Value, usage: &Value) -> Res {
    let usage = usage.to_string();
    store::with(ctx, |c| {
        c.run(
            "DELETE FROM prints WHERE printer=? AND state='expected'",
            std::slice::from_ref(printer),
        )?;
        c.run(
            "INSERT INTO prints(printer, title, state, usage, slots, at) VALUES(?,?,'expected',?,'[]',?)",
            &[printer.clone(), title.clone(), json!(usage), now()],
        )?;
        Ok(Value::Null)
    })
}

fn strings(v: &Value) -> BTreeSet<String> {
    v.as_array().into_iter().flatten().map(text).collect()
}

/// Call with each new report. `active` is the slot feeding right now, if any.
pub fn observe(ctx: &Ctx, printer: &Value, report: &Obj, active: &Value) -> Res {
    let state = Some(at(report, "gcode_state"))
        .filter(|v| truthy(v))
        .map(text)
        .unwrap_or_default();
    let title = ["subtask_name", "gcode_file"]
        .iter()
        .map(|k| at(report, k))
        .find(|v| truthy(v));
    let title: String = title.map_or_else(|| "A print".into(), text).chars().take(200).collect();
    let mut pct = float(at(report, "mc_percent")).unwrap_or(0.0).clamp(0.0, 100.0);
    let mut active = strings(active);
    let warming = ["PREPARE", "SLICING"].contains(&state.as_str());
    if warming {
        // until plastic flows, the printer still names the last job's slot, and its percentage counts heating up
        active.clear();
        pct = 0.0;
    }
    let busy = warming || ["RUNNING", "PAUSE"].contains(&state.as_str());
    let ended = ["FINISH", "FAILED", "IDLE"].contains(&state.as_str());

    let over = store::with(ctx, |c| {
        let me = || [printer.clone()];
        let mut row = c.row("SELECT * FROM prints WHERE printer=? AND state='running'", &me())?;
        let done = row.take_if(|r| ended || (busy && r["title"] != title));
        if let Some(r) = &done {
            c.run("UPDATE prints SET state='closing' WHERE id=?", &[r["id"].clone()])?;
        }
        if busy {
            let row = match row {
                Some(r) => r,
                None => {
                    let expected = c.row("SELECT * FROM prints WHERE printer=? AND state='expected'", &me())?;
                    if let Some(e) = expected.filter(|e| e["title"] == title) {
                        c.run(
                            "UPDATE prints SET state='running', at=? WHERE id=?",
                            &[now(), e["id"].clone()],
                        )?;
                        e
                    } else {
                        c.run(
                            "INSERT INTO prints(printer, title, state, slots, at) VALUES(?,?,'running','[]',?)",
                            &[printer.clone(), json!(title), now()],
                        )?;
                        c.row("SELECT * FROM prints WHERE id=?", &[json!(c.new_id())])?
                            .ok_or_else(|| Fail::Broken("the print just added is gone".into()))?
                    }
                }
            };
            let mut seen = strings(&parse(&row["slots"]));
            seen.append(&mut active);
            c.run(
                "UPDATE prints SET pct=?, slots=? WHERE id=?",
                &[json!(pct), json!(json!(seen).to_string()), row["id"].clone()],
            )?;
        }
        Ok(done)
    })?;
    if let Some(r) = over {
        let whole = state == "FINISH" && r["title"] == title;
        close(
            ctx,
            &r,
            if whole {
                1.0
            } else {
                r["pct"].as_f64().unwrap_or(0.0) / 100.0
            },
        )?;
    }
    Ok(Value::Null)
}

fn close(ctx: &Ctx, r: &Obj, done: f64) -> Res<()> {
    let mut ask = vec![];
    if truthy(&r["usage"]) {
        let job = json!(format!("print {}", r["id"]));
        let paid = parse(&r["charged"]); // by a spool that was swapped halfway
        let rest: Vec<Value> = store::totals(&parse(&r["usage"]))
            .into_iter()
            .map(|(slot, g)| {
                let paid = slot.as_str().and_then(|s| paid[s].as_f64()).unwrap_or(0.0);
                json!({"slot": slot, "grams": (g * done - paid).max(0.0)})
            })
            .collect();
        store::use_slots(ctx, &r["printer"], &job, &json!(rest), &json!(1.0), &r["title"])?;
    }
    store::with(ctx, |c| {
        if !truthy(&r["usage"]) {
            let untagged = "SELECT 1 FROM slots JOIN spools ON spools.id=spool_id WHERE printer=? AND slot=? AND sure=1 AND uuid IS NULL";
            for s in strings(&parse(&r["slots"])) {
                if c.row(untagged, &[r["printer"].clone(), json!(s)])?.is_some() {
                    ask.push(s);
                }
            }
        }
        let state = if ask.is_empty() { "done" } else { "ask" };
        c.run(
            "UPDATE prints SET state=?, slots=?, pct=?, at=? WHERE id=?",
            &[
                json!(state),
                json!(json!(ask).to_string()),
                json!(done * 100.0),
                now(),
                r["id"].clone(),
            ],
        )
    })
}

/// Finished prints whose filament use only the person can tell us.
pub fn questions(ctx: &Ctx) -> Res {
    store::with(ctx, |c| {
        let mut out = vec![];
        for r in c.rows("SELECT * FROM prints WHERE state='ask' ORDER BY id DESC LIMIT 10", &[])? {
            let mut spools = vec![];
            for s in strings(&parse(&r["slots"])) {
                let held = c.row(
                    "SELECT spool_id FROM slots WHERE printer=? AND slot=?",
                    &[r["printer"].clone(), json!(s)],
                )?;
                spools.extend(held.map(|h| h["spool_id"].clone()));
            }
            if !spools.is_empty() {
                let done = r["pct"].as_f64().unwrap_or(0.0) / 100.0;
                out.push(
                    json!({"print": r["id"], "printer": r["printer"], "title": r["title"], "at": r["at"], "done": done,
                                "spools": spools}),
                );
            }
        }
        Ok(json!(out))
    })
}

/// grams: {spool number: grams}. Leave it out to skip the question.
pub fn answer(ctx: &Ctx, print: &Value, grams: &Value) -> Res {
    let Some(id) = int(print) else {
        return no("say which print it was, by its number");
    };
    if truthy(grams) && !grams.is_object() {
        return no("grams must be like {\"3\": 12.5}: the spool's number, then the grams");
    }
    store::with(ctx, |c| {
        let Some(r) = c.row("SELECT * FROM prints WHERE id=? AND state='ask'", &[json!(id)])? else {
            return no("that print has already been answered");
        };
        let mut counted = vec![];
        for (spool, g) in grams.as_object().into_iter().flatten() {
            let g = store::grams(g, "amount used", true)?;
            if g == 0.0 {
                continue;
            }
            let s = store::row(c, &json!(spool))?;
            let job = format!("{}/print {}", text(&r["printer"]), r["id"]);
            if store::charge(c, &s["id"], g, Some(&job), r["title"].as_str())? {
                counted.push(json!({"spool": s["id"], "grams": g}));
            }
        }
        c.run("UPDATE prints SET state='done' WHERE id=?", &[r["id"].clone()])?;
        Ok(json!({"counted": counted}))
    })
}
