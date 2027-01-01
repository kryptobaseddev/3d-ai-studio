//! What the terminal's commands do, for agents that only reach the app: turning, pictures, STEP, earlier versions, the slicer, known
//! printers, examples and the check-up. The work itself is in `studio3d_models`, the same for both.

use super::word;
use crate::{
    agents::{Call, Out, picture, words},
    each, file_name, stem,
};
use serde_json::{Value, json};
use std::fs;
use studio3d_designs::Draft;
use studio3d_models::{check, look, profiles, slicers};
use studio3d_prints::designs;
use studio3d_spools::{
    Res, no,
    py::{Obj, at, float, int, truthy},
};

/// A file's name in the app from a model's own, with this at its end.
fn beside(name: &str, end: &str) -> String {
    format!("{}{end}", stem(&file_name(name)))
}

fn orient(c: &Call, a: &Obj) -> Res<Out> {
    let name = word(a, "file", "");
    let (from, printer) = (c.file(&name)?, word(a, "printer", ""));
    let printer = Some(printer.as_str()).filter(|p| !p.is_empty());
    let (file, limit) = (beside(&name, "-turned.stl"), float(at(a, "overhang")).unwrap_or(50.0));
    let to = c.desk.uploads.join(&file);
    let mut out = check::orient(c.desk.ctx(), &from, Some(&to), limit, printer)?;
    if let Some(o) = out.as_object_mut() {
        o.shift_remove("written");
    }
    out["file"] = file.clone().into();
    out["link"] = c.link(&to, &file).into();
    Ok(out.into())
}

fn views(c: &Call, a: &Obj) -> Res<Out> {
    let from = c.file(&word(a, "file", ""))?;
    let asked: Vec<String> = each(at(a, "views")).filter_map(|v| Some(v.as_str()?.into())).collect();
    let asked = if asked.is_empty() {
        "front,right,top,iso".into()
    } else {
        asked.join(",")
    };
    if asked.split(',').count() > 7 {
        return no("seven views at most");
    }
    let size = usize::try_from(int(at(a, "size")).unwrap_or(600))
        .unwrap_or(0)
        .min(1600);
    let tmp = Draft::new()?;
    let made = check::render(&from, Some(tmp.0.clone()), &asked, &word(a, "color", "#9aa7b2"), size)?;
    let all = made["views"].as_object().cloned().unwrap_or_default();
    let mut out = vec![words(&json!({"views": all.keys().collect::<Vec<_>>()}))];
    for p in all.values().filter_map(Value::as_str) {
        out.push(picture(p.as_ref())?);
    }
    Ok(Out::Blocks(out))
}

fn step(c: &Call, a: &Obj) -> Res<Out> {
    let name = word(a, "file", "");
    let (from, file) = (c.file(&name)?, beside(&name, ".step"));
    // what the chat and a form can take has no STEP among it, so it lies in a folder of its own
    let dir = c.desk.out.join("_step");
    fs::create_dir_all(&dir)?;
    let to = dir.join(&file);
    let mut out = check::to_step(&from, Some(to.clone()))?;
    out["step"] = file.clone().into();
    out["link"] = c.link(&to, &file).into();
    Ok(out.into())
}

fn history(c: &Call, a: &Obj) -> Res<Out> {
    let name = word(a, "design", "");
    let d = designs::find(&c.desk.prints(), &name)?;
    let back = match int(at(a, "back")) {
        None => None,
        Some(n) => Some(u64::try_from(n).or_else(|_| no("back is the number of an earlier version"))?),
    };
    let mut out = check::history(d.parent().unwrap_or(&d), Some(&file_name(&d)), back)?;
    if let Some(o) = out.as_object_mut() {
        o.shift_remove("bundle_dir");
    }
    Ok(out.into())
}

fn slicer(c: &Call, a: &Obj) -> Res<Out> {
    let name = word(a, "how_to_install", "");
    let mut out = if name.is_empty() {
        look::slicer(c.desk.ctx(), truthy(at(a, "profiles")))?
    } else {
        slicers::install(c.desk.ctx(), &name, false)?
    };
    if !name.is_empty() {
        out["hint"] = "Only a person puts a program on the app's computer: `studio3d slicer install --yes` there does these steps".into();
    }
    Ok(out.into())
}

fn known(c: &Call, a: &Obj) -> Res<Out> {
    let all = profiles::find(c.desk.ctx(), &word(a, "search", ""))?;
    let rows = if truthy(at(a, "full")) {
        all
    } else {
        all.iter().map(profiles::brief).collect()
    };
    Ok(json!({"count": rows.len(), "printers": rows}).into())
}

fn profile(c: &Call, a: &Obj) -> Res<Out> {
    let mut said = profile_of(c, a)?;
    if let Some(d) = said.as_object_mut() {
        d.retain(|k, _| !["config_dir", "saved"].contains(&k.as_str())); // where things are on the server is nobody's business
    }
    Ok(said.into())
}

fn profile_of(c: &Call, a: &Obj) -> Res {
    let (ctx, name, printer) = (c.desk.ctx(), word(a, "name", ""), word(a, "printer", ""));
    let name = Some(name.as_str()).filter(|n| !n.is_empty());
    let change = |go: &dyn Fn() -> Res| c.desk.need("settings").and_then(|()| go());
    Ok(match word(a, "action", "list").as_str() {
        "list" => profiles::all(ctx),
        "show" => profiles::show(ctx, name)?,
        "use" => match name {
            Some(n) => change(&|| profiles::switch(ctx, n))?,
            None => return no("which one? Give its name"),
        },
        "add" if printer.is_empty() => return no("which printer? Give words that find it, such as \"bambu a1\""),
        "add" => change(&|| {
            profiles::add(
                ctx,
                &profiles::New {
                    name,
                    printer: &printer,
                    colors: &word(a, "colors", ""),
                    material: &word(a, "material", "PLA"),
                    ams: at(a, "ams").as_bool(),
                    activate: at(a, "activate") != &Value::Bool(false),
                },
            )
        })?,
        _ => return no("action is list, show, use or add"),
    })
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let word = |k: &str| Some(word(a, k, "")).filter(|w| !w.is_empty());
    let ctx = c.desk.ctx();
    Some(match name {
        "model_orient" => orient(c, a),
        "model_views" => views(c, a),
        "model_step" => step(c, a),
        "design_history" => history(c, a),
        "slicer_info" => slicer(c, a),
        "printers_known" => known(c, a),
        "printer_profiles" => profile(c, a),
        "script_examples" => look::examples(word("show").as_deref()).map(Into::into),
        "design_styles" => look::style(ctx, word("name").as_deref()).map(Into::into),
        "app_checkup" => Ok(look::doctor(ctx).into()),
        _ => return None,
    })
}
