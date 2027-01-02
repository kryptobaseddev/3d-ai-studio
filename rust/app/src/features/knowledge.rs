//! What an agent can read before it models: guides, specialist roles, printing rules and design references. And what is kept about the
//! person, which is in the web server's store (web/src/server/knowledge/mine.server.ts).

use super::word;
use crate::{
    Request, Said,
    agents::{Call, Out},
    each, gone, runtime, serve, some,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::PathBuf};
use studio3d_models::{check, look};
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, at, int, or_text, repr, truthy},
};

// ---- guides and roles

const KINDS: [(&str, &str); 2] = [("skill", "skills"), ("agent", "agents")];

fn folder(ctx: &Ctx, kind: &str) -> PathBuf {
    let root = ctx.data.ancestors().nth(2).unwrap_or(&ctx.data);
    root.join("registry").join(kind)
}

fn path(ctx: &Ctx, kind: &str, name: &str) -> PathBuf {
    let all = folder(ctx, kind);
    if kind == "skills" {
        all.join(name).join("SKILL.md")
    } else {
        all.join(format!("{name}.md"))
    }
}

fn list(ctx: &Ctx, kind: &str) -> Vec<Value> {
    let all = fs::read_dir(folder(ctx, kind)).into_iter().flatten().flatten();
    let names: BTreeSet<String> = all
        .filter_map(|e| Some(e.file_name().to_str()?.trim_end_matches(".md").to_string()))
        .collect();
    let about = |text: &str| {
        let mut lines = text.lines();
        lines.next().filter(|l| l.trim_end() == "---")?;
        let mut head = lines.take_while(|l| l.trim_end() != "---");
        head.find_map(|l| Some(l.strip_prefix("description:")?.trim().to_string()))
    };
    let one = |n: String| {
        let text = fs::read_to_string(path(ctx, kind, &n)).ok()?;
        Some(json!({"id": n, "description": about(&text).unwrap_or_default()}))
    };
    names.into_iter().filter_map(one).collect()
}

fn read(ctx: &Ctx, kind: &str, name: &str) -> Res<String> {
    let all: Vec<String> = list(ctx, kind).iter().map(|x| or_text(&x["id"])).collect();
    if !all.iter().any(|n| n == name) {
        return gone(format!(
            "there is none called {}; there are {}",
            repr(&name.into()),
            all.join(", ")
        ));
    }
    Ok(fs::read_to_string(path(ctx, kind, name))?)
}

pub fn resources(ctx: &Ctx) -> Vec<Value> {
    let of = |(k, folder): &(&str, &str)| {
        list(ctx, folder)
            .into_iter()
            .map(|x| {
                let uri = format!("{k}://{}", or_text(&x["id"]));
                json!({"uri": uri, "name": x["id"], "description": x["description"], "mimeType": "text/markdown"})
            })
            .collect::<Vec<_>>()
    };
    KINDS.iter().flat_map(of).collect()
}

pub fn read_resource(ctx: &Ctx, uri: &str) -> Res<String> {
    let (kind, name) = uri.split_once("://").unwrap_or((uri, ""));
    match KINDS.iter().find(|(k, _)| *k == kind) {
        Some((_, folder)) => read(ctx, folder, name),
        None => gone("no such resource"),
    }
}

fn reference(ctx: &Ctx, a: &Obj) -> Res {
    let (subject, style) = (word(a, "subject", ""), word(a, "style", ""));
    if !subject.is_empty() {
        let style = if style.is_empty() { "clean" } else { &style };
        return Ok(look::reference(ctx, Some(&subject), style)?["brief"].take());
    }
    let mut out = look::reference(ctx, None, "")?;
    out["styles"] = look::style(ctx, None)?["styles"].take();
    if !style.is_empty() {
        out["style"] = look::style(ctx, Some(&style)).map_or(Value::Null, |mut s| s["style"].take());
    }
    Ok(out)
}

fn check_model(c: &Call, a: &Obj) -> Res {
    let printer = word(a, "printer", "");
    let how = check::Look {
        material: &word(a, "material", "PLA"),
        printer: Some(printer.as_str()).filter(|p| !p.is_empty()),
        profile: None,
        multicolor: false,
        repair: true,
        slice: truthy(at(a, "slice")),
        pieces: int(at(a, "pieces")).unwrap_or(1),
        with: None,
    };
    check::validate(c.desk.ctx(), &c.file(&word(a, "file", ""))?, &how)
}

// ---- knowledge that arrives

/// What a rule that ships may set. The numbers have limits of their own, and nothing here can harm a printer or a plate.
#[rustfmt::skip]
const PROCESS: [&str; 29] = [
    "support_type", "support_style", "support_threshold_angle", "wall_generator", "wall_loops", "sparse_infill_density", "sparse_infill_pattern",
    "top_surface_speed", "outer_wall_speed", "inner_wall_speed", "initial_layer_speed", "ironing_type", "brim_type", "brim_width", "seam_position",
    "top_shell_layers", "bottom_shell_layers", "enable_support", "detect_thin_wall", "infill_direction", "only_one_wall_top",
    "slowdown_for_curled_perimeters", "enable_overhang_speed", "top_surface_acceleration", "support_top_z_distance", "support_interface_spacing",
    "layer_height", "seam_slope_type", "wall_transition_angle",
];
const FILAMENT: [&str; 4] = [
    "slow_down_layer_time",
    "slow_down_min_speed",
    "filament_retraction_length",
    "filament_z_hop",
];

struct Tables {
    printers: Vec<String>,
    materials: Vec<String>,
    goals: Vec<String>,
}

/// The keys of the printers, goals or materials.
pub fn keys(ctx: &Ctx, which: &str) -> Res<Vec<String>> {
    let all = studio3d_settings::choices(ctx, which)?;
    Ok(all.into_iter().map(|(k, _)| k).collect())
}

fn tables(ctx: &Ctx) -> Res<Tables> {
    let keys = |k: &str| keys(ctx, k);
    Ok(Tables {
        printers: keys("printers")?,
        materials: keys("materials")?,
        goals: keys("goals")?,
    })
}

fn check_set(ctx: &Ctx, printer: &str, material: &str, goal: &str, set: &Value) -> Res {
    let s = json!({"printer": printer, "material": material, "goal": goal, "brand": null});
    let ask = json!({"s": s, "changes": set});
    studio3d_settings::call(ctx, "options.check", ask.as_object().unwrap_or(&Obj::new()))
}

/// Not every printer takes every material: an open one can't print ABS. Anything else that goes wrong here is a fault.
fn takes(ctx: &Ctx, printer: &str, material: &str) -> Res<bool> {
    match check_set(ctx, printer, material, "everyday", &json!({})) {
        Ok(_) => Ok(true),
        Err(Fail::Value(why)) if why.contains("can't print") && !matches!(material, "PLA" | "PETG") => Ok(false),
        Err(e) => Err(e),
    }
}

/// Only what shipped knowledge may set at all.
fn may_set(id: &str, set: &Obj) -> Res<()> {
    for (kind, d) in set {
        let may: &[&str] = match kind.as_str() {
            "process" => &PROCESS,
            "filament" => &FILAMENT,
            _ => &[],
        };
        let Some(d) = d.as_object() else {
            return no(format!("{id}: not something this version can read"));
        };
        let odd: BTreeSet<&str> = d.keys().map(String::as_str).filter(|k| !may.contains(k)).collect();
        if !odd.is_empty() {
            let odd: Vec<&str> = odd.into_iter().collect();
            return no(format!("{id}: may not set {}", odd.join(", ")));
        }
    }
    Ok(())
}

/// Is knowledge that came in by itself fit to use? The web server asks before it takes any.
fn fit(ctx: &Ctx, files: &Value) -> Res<()> {
    let bad = || Fail::Value("that isn't knowledge this version can read".into());
    let (Some(lines), Some(rules)) = (files["lines"].as_array(), files["rules"].as_array()) else {
        return Err(bad());
    };
    for x in lines {
        let (lo, hi) = match or_text(&x["material"]).split('-').next().unwrap_or_default() {
            "PLA" => (170.0, 265.0),
            "PETG" => (210.0, 285.0),
            "ABS" | "ASA" => (220.0, 300.0),
            _ => (150.0, 350.0),
        };
        let within = |r: &Value, lo: f64, hi: f64| match (r[0].as_f64(), r[1].as_f64()) {
            (Some(a), Some(b)) => lo <= a && a <= b && b <= hi,
            _ => false,
        };
        let name = || format!("{} {}", or_text(&x["brand"]), or_text(&x["line"]));
        if !each(&x["nozzle"]).all(|s| within(&s["c"], lo, hi)) {
            return no(format!("{}: the nozzle temperature is out of bounds", name()));
        }
        if truthy(&x["bed_c"]) && !within(&x["bed_c"], 0.0, 120.0) {
            return no(format!("{}: the plate temperature is out of bounds", name()));
        }
    }
    for r in rules {
        let id = or_text(&r["id"]);
        let Some(set) = r["set"]
            .as_object()
            .filter(|_| r["when"].is_object() && r["leave"].is_array())
        else {
            return no(format!("{id}: not a rule this version can read"));
        };
        may_set(&id, set)?;
    }
    for p in each(&files["problems"]) {
        for set in each(&p["steps"]).filter_map(|s| s["set"].as_object()) {
            may_set(&or_text(&p["id"]), set)?;
        }
    }
    if ctx.bambu.is_none() {
        return Ok(());
    }
    let t = tables(ctx)?;
    let meant = |r: &Value, k: &str, v: &str| !r["when"][k].is_array() || each(&r["when"][k]).any(|x| x == v);
    for printer in &t.printers {
        for m in &t.materials {
            if !takes(ctx, printer, m)? {
                continue;
            }
            for set in each(&files["problems"])
                .flat_map(|p| each(&p["steps"]))
                .map(|s| &s["set"])
            {
                if set.is_object() {
                    check_set(ctx, printer, m, "everyday", set)?;
                }
            }
            for goal in &t.goals {
                for r in rules
                    .iter()
                    .filter(|r| meant(r, "material", m) && meant(r, "goal", goal))
                {
                    check_set(ctx, printer, m, goal, &r["set"])?;
                }
            }
        }
    }
    Ok(())
}

/// Can one person's rule be used where it applies? Answers what it would set, in words.
fn fit_own(ctx: &Ctx, rule: &Value) -> Res {
    let t = tables(ctx)?;
    let when = &rule["when"];
    let some_of = |k: &str| {
        let all: Vec<String> = each(&when[k]).map(or_text).collect();
        Some(all).filter(|a| !a.is_empty())
    };
    let on = some_of("printer");
    let printers: Vec<&String> = t
        .printers
        .iter()
        .filter(|p| on.as_ref().is_none_or(|on| on.contains(&p.to_uppercase())))
        .collect();
    let says = or_text(&when["brand"]["has"]); // "sunlu petg" is about PETG
    let named = t
        .materials
        .iter()
        .filter(|m| says.contains(&m.to_lowercase()))
        .max_by_key(|m| m.len());
    let sorted = |all: &[String]| {
        let mut all = all.to_vec();
        all.sort();
        all
    };
    let about = some_of("material").or(named.map(|m| vec![m.clone()]));
    let mats = about.clone().unwrap_or_else(|| sorted(&t.materials));
    let goals = some_of("goal").unwrap_or_else(|| sorted(&t.goals));
    if printers.is_empty()
        || !mats.iter().all(|m| t.materials.contains(m))
        || !goals.iter().all(|g| t.goals.contains(g))
    {
        return no(format!(
            "printers are {}; materials {}; goals {}",
            t.printers
                .iter()
                .map(|p| p.to_uppercase())
                .collect::<Vec<_>>()
                .join(", "),
            sorted(&t.materials).join(", "),
            sorted(&t.goals).join(", ")
        ));
    }
    let set = crate::need(rule, "set")?;
    let parts = set
        .as_object()
        .filter(|s| s.keys().all(|k| k == "process" || k == "filament") && s.values().any(truthy));
    let Some(parts) = parts else {
        return no("set is {process or filament: {setting: value}}");
    };
    if ctx.bambu.is_none() {
        return no("this needs Bambu Studio's list of settings, which isn't installed here");
    }
    let mut fits = false;
    for printer in printers {
        for m in &mats {
            if !takes(ctx, printer, m)? {
                continue;
            }
            fits = true;
            for g in &goals {
                check_set(ctx, printer, m, g, set)?;
            }
        }
    }
    if !fits {
        return no(format!("that printer can't print {}", mats.join(" or ")));
    }
    let mut says = vec![];
    for (kind, d) in parts {
        for (k, v) in d.as_object().into_iter().flatten() {
            let (name, unit) = studio3d_settings::named(ctx, kind, k)?;
            let unit = if unit.contains("or") || unit.is_empty() {
                String::new()
            } else {
                format!(" {unit}")
            };
            says.push(format!(
                "{name} {}{unit}",
                if v.is_boolean() { v.to_string() } else { or_text(v) }
            ));
        }
    }
    Ok(json!({"material": about, "says": says}))
}

// ---- the two ways in

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let ctx = r.desk.ctx();
    let done: Res = match (asked, private) {
        ("GET /api/know", false) => r.desk.ask("know.guide", json!({})),
        ("GET /api/know/filament", false) => {
            let q = |k: &str| Some(r.q(k)).filter(|v| !v.is_empty());
            let grams = q("need_g").map(str::parse::<f64>).transpose();
            grams
                .map_err(|_| Fail::Value("need_g is not a number".into()))
                .and_then(|g| {
                    r.desk.ask(
                        "know.choose",
                        json!({"use": r.q("use"), "printer": q("printer"), "need_g": g, "material": q("material"), "model": q("model")}),
                    )
                })
        }
        ("POST /private/knowledge/check", true) => r.json().and_then(|d| fit(ctx, &d)).map(|()| json!({"ok": true})),
        ("POST /private/knowledge/rule", true) => r.json().and_then(|d| fit_own(ctx, &d)),
        _ => return None,
    };
    Some(done.map(Into::into))
}

/// What this person and their agents keep.
fn own(c: &Call, what: &str, a: &Obj) -> Res {
    let user = c.desk.known().user;
    if user.is_empty() || c.local {
        return runtime("this works while the app is running, through its own address for agents");
    }
    let mut ask = json!({"do": what, "user": user, "agent": c.who});
    for (k, v) in a.iter().filter(|(_, v)| truthy(v)) {
        ask[k] = v.clone();
    }
    let (status, said) = serve::ask_web(&c.desk.app, "/api/knowledge/agent", &ask)
        .ok_or_else(|| Fail::Runtime("what is kept about this person can't be reached right now".into()))?;
    if status < 300 {
        return Ok(said);
    }
    no(some(&said, "error").unwrap_or("that didn't work"))
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let ctx = c.desk.ctx();
    let id = || word(a, "id", "");
    Some(match name {
        "list_skills" => Ok(Value::from(list(ctx, "skills")).into()),
        "list_agents" => Ok(Value::from(list(ctx, "agents")).into()),
        "load_skill" => read(ctx, "skills", &id()).map(|t| Value::from(t).into()),
        "load_agent" => read(ctx, "agents", &id()).map(|t| Value::from(t).into()),
        "look_up" => {
            let most = int(at(a, "count")).map_or(4, |n| n.clamp(1, 10) as usize);
            studio3d_know::search(ctx, &word(a, "question", ""), most).map(|r| json!({"rules": r}).into())
        }
        "design_reference" => reference(ctx, a).map(Into::into),
        "model_check" => check_model(c, a).map(Into::into),
        "memory_read" => own(c, "list", a).map(Into::into),
        "memory_keep" => {
            let what = if truthy(at(a, "title")) { "note" } else { "remember" };
            own(c, what, a).map(Into::into)
        }
        "memory_keep_setting" => own(c, "setting", a).map(Into::into),
        "memory_forget" => own(c, "forget", a).map(Into::into),
        _ => return None,
    })
}
