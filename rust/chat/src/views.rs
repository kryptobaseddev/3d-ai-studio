//! What Claude is told besides the person's own words: what is connected, the model now, and what is on their screen. What the page names
//! only ever becomes words here; the tools look things up again for themselves.

use crate::work::{Desk, Work};
use serde_json::{Value, json};
use std::path::Path;
use studio3d_designs::list;
use studio3d_maker::keys;
use studio3d_spools::{
    Res, no,
    py::{Obj, at, or_text, repr, short, text, truthy},
};

const SCREENS: [(&str, &str); 8] = [
    ("prints", "My prints, the list of every print made ready"),
    ("printers", "the Printers screen"),
    ("printing", "the Printing screen, with what every printer is doing now"),
    ("plates", "the list of build plates"),
    ("spools", "the Filament screen, with every spool and printer slot"),
    ("designs", "the list of ready-made designs"),
    ("find", "the search for models on other sites"),
    ("settings", "Settings"),
];

/// A print's own record.
pub fn plan(out: &Path, job: &str) -> Res<Obj> {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let fine = job.bytes().next().is_some_and(plain) && job.bytes().all(|b| plain(b) || b == b'_' || b == b'-');
    let found = fine
        .then(|| studio3d_prints::json_file(&out.join(job).join("plan.json")))
        .flatten();
    let Some(p) = found else {
        return no(format!(
            "there is no print called {}; my_prints lists them",
            repr(&job.into())
        ));
    };
    Ok(p)
}

fn print(out: &Path, job: &str) -> Option<String> {
    let p = plan(out, job).ok()?;
    let mut facts = Obj::from_iter([("job".into(), job.into())]);
    for k in ["printer", "material", "goal", "size_mm", "issues"] {
        if truthy(at(&p, k)) {
            facts.insert(k.into(), p[k].clone());
        }
    }
    let said = studio3d_prints::about::read(&out.join(job), &p);
    facts.extend(said.into_iter().filter(|(_, v)| truthy(v)));
    let changes = at(&p, "changes").as_object().cloned().unwrap_or_default();
    let changes: Obj = changes.into_iter().filter(|(_, v)| truthy(v)).collect();
    facts.insert("changed_settings".into(), changes.into());
    let s = p.get("slice")?;
    let sliced = if s["sliced"] == true {
        let known = ["print_time", "filament_g"].into_iter().filter(|k| !s[*k].is_null());
        Value::Object(known.map(|k| (k.into(), s[k].clone())).collect())
    } else {
        format!("no: {}", text(&s["reason"])).into()
    };
    facts.insert("sliced".into(), sliced);
    Some(format!("a print that is ready, {}", Value::from(facts)))
}

/// One line about what they have open, or None when it says nothing.
pub fn looking(w: &Work, at: &Value) -> Option<String> {
    let at = at.as_str()?;
    if let Some((_, what)) = SCREENS.iter().find(|(k, _)| *k == at) {
        return Some(format!("They have {what} open."));
    }
    let (kind, it) = at.split_once(':')?;
    let odd = |c: char| (c as u32) < 32 || c == '[' || c == ']';
    if it.is_empty() || it.chars().count() > 160 || it.contains(odd) {
        return None;
    }
    let what = match kind {
        "print" => print(w.out(), it)?,
        "plate" => {
            let p = w.ask("plate.read", json!({"out": w.out(), "id": it})).ok()?;
            let names: Vec<&Value> = p["objects"].as_array()?.iter().map(|o| &o["name"]).take(20).collect();
            format!(
                "the build plate {}, id {}, for the {}, holding {}",
                p["name"],
                text(&p["id"]),
                text(&p["printer"]["model"]),
                json!(names)
            )
        }
        "design" => {
            let t = list::get(&w.ctx, &w.me, it).ok()?;
            format!("the form of the ready-made design {}, id {}", json!(t.name), t.id)
        }
        "file" => {
            let name = it.rsplit('/').next().unwrap_or_default();
            if name.is_empty() || !w.out().join("_uploads").join(name).is_file() {
                return None;
            }
            format!("the page that gets the file {} ready to print", json!(name))
        }
        "spool" => format!("spool {} on the Filament screen", json!(it)),
        _ => return None,
    };
    Some(format!(
        "On their screen: {what}. \"This\" or \"it\" means that, unless they are talking about the model in this chat."
    ))
}

fn brief(v: &Value) -> String {
    match v.as_f64() {
        Some(x) if v.is_number() => short(x),
        _ => repr(v).chars().take(60).collect(),
    }
}

/// What the app adds to a message, fixed at the moment it is sent. The system text never changes, so it stays cached.
pub fn facts(desk: &Desk, attachments: &Value, at: &Value) -> Res<String> {
    let w = Work::new(desk, std::sync::Arc::default())?;
    let s = keys::status(&w.ctx)?;
    let mut out = vec![];
    for a in attachments.as_array().into_iter().flatten() {
        out.push(studio3d_find::attach::said(&desk.root, &or_text(a))?);
    }
    let all = [("meshy", "meshy"), ("blender", "blender (their open window)")];
    let on: Vec<&str> = all
        .into_iter()
        .filter(|(k, _)| s[*k]["connected"] == true)
        .map(|(_, n)| n)
        .collect();
    out.push(format!(
        "Connected extras: {}.",
        if on.is_empty() { "none".into() } else { on.join(", ") }
    ));
    let more = if s["blender"]["engine"]["ready"] == true {
        " and Blender."
    } else {
        ". Blender isn't set up."
    };
    out.push(format!("shape_model can use: Sculta{more}"));
    let saved = w.ask("printer.list_printers", json!({}))?;
    let saved = saved.as_array().into_iter().flatten();
    let saved: Vec<String> = saved
        .map(|p| format!("{} ({})", text(&p["name"]), text(&p["model"]).to_uppercase()))
        .collect();
    out.push(format!(
        "Saved printers: {}.",
        if saved.is_empty() {
            "none yet".into()
        } else {
            saved.join(", ")
        }
    ));
    if !w.versions().is_empty() {
        let now = w.info(None)?;
        let dials: Vec<String> = w
            .params(&now)?
            .iter()
            .take(16)
            .filter(|p| !p["value"].is_null() && p["value"] != "")
            .map(|p| format!("{}={}", text(&p["name"]), brief(&p["value"])))
            .collect();
        let dials = if dials.is_empty() {
            String::new()
        } else {
            format!(", settings at {}", dials.join(", "))
        };
        out.push(format!(
            "Current model: {}, version {}{dials}.",
            json!(now["name"]),
            text(&now["version"])
        ));
    }
    out.extend(looking(&w, at));
    Ok(out.join(" "))
}
