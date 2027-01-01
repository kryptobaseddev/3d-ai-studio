//! The printers there are, and the person's own saved under a name. Twin of harness/studio3d/profiles.py. A profile is a YAML file;
//! it is written as JSON, which every YAML reader takes.

use crate::place::{read, words};
use serde_json::{Value, json};
use std::fs;
use studio3d_spools::{
    Ctx, Res, keep, no,
    py::{Obj, truthy},
};

/// Every printer the app knows.
fn known(ctx: &Ctx) -> Res<Vec<Value>> {
    let mut db = read(&ctx.data.join("data/printers.json"))?;
    Ok(match db["printers"].take() {
        Value::Array(all) => all,
        _ => vec![],
    })
}

/// Those with all the words in their maker, model or short name.
pub fn find(ctx: &Ctx, query: &str) -> Res<Vec<Value>> {
    let plain = |s: &str| s.to_lowercase().replace('-', " ");
    let query = plain(query);
    let mut all = known(ctx)?;
    all.retain(|p| {
        let hay = plain(&["make", "model", "slug"].map(|k| words(&p[k])).join(" "));
        query.split_whitespace().all(|w| hay.contains(w))
    });
    Ok(all)
}

pub fn brief(p: &Value) -> Value {
    json!({"slug": p["slug"], "make": p["make"], "model": p["model"], "build_volume_mm": p["build_volume_mm"], "nozzle_mm": p["nozzle_mm"],
           "ams": p["ams"]["name"], "max_colors": p["ams"]["max_colors"], "presets": p["presets"].as_array().map_or(0, Vec::len)})
}

pub fn slug(name: &str) -> String {
    let parts: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut s = parts.join("-");
    s.truncate(48);
    if s.is_empty() { "model".into() } else { s }
}

fn list(ctx: &Ctx) -> Value {
    read(&ctx.config.join("profiles.json")).unwrap_or_else(|_| json!({"active": null, "profiles": []}))
}

/// One of them, with what follows from it.
fn load(ctx: &Ctx, name: &str) -> Option<Value> {
    let path = ctx.config.join("profiles").join(format!("{}.yaml", slug(name)));
    let mut p: Value = serde_saphyr::from_str(&fs::read_to_string(path).ok()?).ok()?;
    p.is_object().then(|| {
        p["process_profile"] = process(&p).into();
        p["multicolor_capable"] = (truthy(&p["ams_enabled"]) && p["max_colors"].as_i64() > Some(1)).into();
        p
    })
}

/// Which walls and overhangs suit it.
fn process(p: &Value) -> &'static str {
    match (words(&p["process"]), p["nozzle_mm"].as_f64()) {
        ("resin", _) => "resin",
        (_, Some(n)) if n > 0.0 && n <= 0.25 => "fdm_0.2",
        _ => "fdm_0.4",
    }
}

pub fn active(ctx: &Ctx) -> Option<Value> {
    load(ctx, list(ctx)["active"].as_str()?)
}

fn keep_list(ctx: &Ctx, l: &Value) -> Res<()> {
    let body = serde_json::to_string_pretty(l).unwrap_or_default();
    Ok(keep::write(&ctx.config.join("profiles.json"), body, keep::USUAL)?)
}

pub struct New<'a> {
    pub name: Option<&'a str>,
    pub printer: &'a str,
    pub colors: &'a str,
    pub material: &'a str,
    pub ams: Option<bool>,
    pub activate: bool,
}

pub fn add(ctx: &Ctx, new: &New) -> Res {
    let all = known(ctx)?;
    let exact = all.into_iter().find(|p| p["slug"] == new.printer);
    let Some(m) = exact.or(find(ctx, new.printer)?.into_iter().next()) else {
        return no(format!(
            "no printer matching {:?}; try `studio3d printers --search`",
            new.printer
        ));
    };
    let or = |v: &Value, usual: Value| if v.is_null() { usual } else { v.clone() };
    let ams = new.ams.unwrap_or(m["ams"]["supported"] == true);
    let colors = new.colors.split(',').map(str::trim).filter(|c| !c.is_empty());
    let filaments: Vec<Value> = colors
        .enumerate()
        .map(|(i, c)| json!({"slot": i + 1, "color": c, "name": format!("Filament {}", i + 1), "material": new.material}))
        .collect();
    let name = new.name.unwrap_or(words(&m["slug"]));
    let most = if ams {
        m["ams"]["max_colors"].as_i64().unwrap_or(1).max(1)
    } else {
        1
    };
    let notes: String = words(&m["notes"]).chars().take(200).collect();
    let p = json!({"name": name, "printer_slug": m["slug"], "make": m["make"], "model": m["model"], "process": or(&m["process"], "fdm".into()),
                   "nozzle_mm": or(&m["nozzle_mm"], json!(0.4)), "build_volume_mm": or(&m["build_volume_mm"], json!([256, 256, 256])),
                   "ams_enabled": ams, "max_colors": most, "material": new.material, "filaments": filaments, "notes": notes});
    let short = slug(name);
    let path = ctx.config.join("profiles").join(format!("{short}.yaml"));
    keep::write(&path, serde_json::to_string_pretty(&p).unwrap_or_default(), keep::USUAL)?;
    let mut l = list(ctx);
    if let Some(names) = l["profiles"].as_array_mut()
        && !names.iter().any(|n| *n == short)
    {
        names.push(short.clone().into());
    }
    if new.activate || !truthy(&l["active"]) {
        l["active"] = short.clone().into();
    }
    keep_list(ctx, &l)?;
    Ok(json!({"saved": path, "active": l["active"] == short, "profile": load(ctx, &short)}))
}

pub fn all(ctx: &Ctx) -> Value {
    let l = list(ctx);
    json!({"active": l["active"], "profiles": l["profiles"], "config_dir": ctx.config})
}

pub fn show(ctx: &Ctx, name: Option<&str>) -> Res {
    let p = name.map_or_else(|| active(ctx), |n| load(ctx, n));
    p.map_or_else(
        || no("no such profile, or none is active"),
        |p| Ok(json!({"profile": p})),
    )
}

pub fn switch(ctx: &Ctx, name: &str) -> Res {
    if load(ctx, name).is_none() {
        return no(format!("no profile {name:?}"));
    }
    let mut l = list(ctx);
    l["active"] = slug(name).into();
    keep_list(ctx, &l)?;
    Ok(json!({"active": l["active"]}))
}

/// The printer to check a model for when nobody named one: the active profile's, else the first one saved in the app.
pub fn usual(ctx: &Ctx) -> Res<String> {
    const OURS: [(&str, &str); 2] = [("bambu-h3c", "h3c"), ("bambu-a1", "a1")];
    let slug = active(ctx).map(|p| words(&p["printer_slug"]).to_string());
    if let Some((_, key)) = OURS.iter().find(|(s, _)| Some(*s) == slug.as_deref()) {
        return Ok((*key).into());
    }
    let saved = studio3d_chat::call(ctx, "printer.list_printers", &Obj::new())?;
    let mut models = saved
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| words(&p["model"]).to_string());
    Ok(models
        .find(|m| OURS.iter().any(|(_, k)| k == m))
        .unwrap_or_else(|| "h3c".into()))
}
