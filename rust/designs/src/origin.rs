//! How a model file was made, kept beside it, so that it can be opened again with its settings.
//!
//! A finished STL is only a shape. What it came from is one of: `{"design": {"tool", "params"}}`, a ready-made design or template with its
//! settings, or `{"script", "sliders", "pieces"}`, a script from the chat with its settings. With "engine" it is a Sculta or Blender
//! script, and "start" is the shape it worked on. Anything else is a plain file, and `why_not` says what that means for the person.

use crate::{Me, broken, list, spaced, templates};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use studio3d_prints::{json_file, origin};
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, at, repr, text, truthy},
};

const PLAIN: &str = "This is a plain 3D file: only the finished shape, with no sizes to change. You can resize, cut or add to it, or ask for a copy with settings.";
const SCULPTED: &str = "This shape was sculpted, so it has no sizes to change. You can resize, cut or add to it.";
const RESIZED: &str =
    "Resizing or changing it as a whole left a plain shape. Open the version before it to change its settings.";
pub const FIXED: &str = "This model has no settings yet. Ask for the ones you want.";
const GONE: &str = "The template it was made with is no longer here, so its settings can't be opened.";

/// Keeps `made` beside a model file, or forgets what was there.
pub fn note(path: &Path, made: Option<&Obj>) -> Res<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".origin");
    let beside = PathBuf::from(beside);
    match made.filter(|m| !m.is_empty()) {
        Some(made) => {
            let mut d = made.clone();
            d.insert("of".into(), origin::digest(path).map_err(broken)?.into());
            keep::write(&beside, spaced(&d.into(), " ")?, 0o644).map_err(broken)
        }
        None if beside.exists() => fs::remove_file(beside).map_err(broken),
        None => Ok(()),
    }
}

fn object(v: Value) -> Option<Obj> {
    match v {
        Value::Object(d) => Some(d),
        _ => None,
    }
}

/// For the folder of a finished design (design.json) or a chat's version (info.json).
pub fn of_folder(d: &Path) -> Option<Obj> {
    let design = || {
        let w = json_file(&d.join("design.json"))?;
        object(json!({"name": w.get("name")?, "design": {"tool": w.get("tool")?, "params": w.get("params")?}}))
    };
    let chat = || {
        let info = json_file(&d.join("info.json"))?;
        let name = info.get("name")?;
        if truthy(at(&info, "design")) {
            return object(json!({"name": name, "design": info["design"]}));
        }
        let script = fs::read_to_string(d.join("script.py")).ok()?;
        let mut made =
            json!({"name": name, "script": script, "sliders": info.get("sliders")?, "pieces": info.get("pieces")?});
        if truthy(at(&info, "engine")) {
            made["engine"] = info["engine"].clone();
            let start = std::path::absolute(d).ok()?.join("start.stl");
            if start.exists() {
                made["start"] = json!(start); // the shape that script worked on
            }
        }
        object(made)
    };
    design().or_else(chat)
}

/// None if the model has settings to change, or a sentence for the person saying why it has none.
pub fn why_not(ctx: &Ctx, me: &Me, made: Option<&Obj>, how: &str) -> Res<Option<&'static str>> {
    if let Some(design) = made.map(|m| at(m, "design")).filter(|d| truthy(d)) {
        let none = Obj::new();
        let params = design["params"].as_object().unwrap_or(&none);
        return match list::made_with(ctx, me, &text(&design["tool"]), params) {
            Ok(_) => Ok(None),
            Err(Fail::Value(_) | Fail::Missing(_)) => Ok(Some(GONE)),
            Err(e) => Err(e),
        };
    }
    if let Some(made) = made.filter(|m| truthy(at(m, "script"))) {
        let start = at(made, "start").as_str().filter(|s| !s.is_empty());
        if start.is_none_or(|s| Path::new(s).exists()) {
            return Ok((!truthy(at(made, "sliders"))).then_some(FIXED));
        }
    }
    Ok(Some(match how {
        "meshy" => SCULPTED,
        "resized" => RESIZED,
        _ => PLAIN,
    }))
}

/// How the model itself was made, under any words and pictures that were added to it.
fn base(mut made: Option<Obj>) -> Option<Obj> {
    while let Some(m) = &made {
        if at(m, "design")["tool"] != "add_to_model" {
            break;
        }
        made = origin::of(Path::new(m["design"]["params"]["model"].as_str()?));
    }
    made
}

/// The mark on a model. A finished shape kept as a template can only be resized, so it still counts as fixed, and so does
/// one that only had words added to it.
pub fn adjustable(ctx: &Ctx, me: &Me, made: Option<Obj>) -> Res<bool> {
    let made = base(made);
    if why_not(ctx, me, made.as_ref(), "file")?.is_some() {
        return Ok(false);
    }
    let design = made.as_ref().map_or(&Value::Null, |m| at(m, "design"));
    Ok(!truthy(design) || !templates::is_shape(ctx, me, &text(&design["tool"]))?)
}

/// [how it was made, the model file, its name] for print:JOB, design:NAME or file:UPLOAD.
pub fn locate(out: &Path, reference: &str) -> Res {
    let (kind, name) = reference.split_once(':').unwrap_or((reference, ""));
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        let short: String = reference.chars().take(80).collect();
        return no(format!("can't open {}", repr(&short.into())));
    }
    let gone = |what: &str| Err(Fail::NoFile(format!("that {what} is gone")));
    let stem = |n: &str| match n.trim_start_matches('.').rfind('.') {
        Some(_) => n.rsplit_once('.').map_or(n, |(s, _)| s).to_string(),
        None => n.to_string(),
    };
    let said = |made: Option<Obj>, p: &Path, name: String| {
        let named = made.as_ref().and_then(|m| m.get("name")).cloned();
        Ok(json!([made, p, named.unwrap_or_else(|| name.into())]))
    };
    match kind {
        "file" => {
            let p = out.join("_uploads").join(name);
            if p.is_file() {
                return Ok(json!([origin::of(&p), p, stem(name)]));
            }
        }
        "design" => {
            let mut all: Vec<PathBuf> = ["_designs", "_tools", "_builds"]
                .iter()
                .map(|r| out.join(r).join(name))
                .collect();
            all.push(newest(&out.join("_maker").join(name)));
            for d in all {
                let p = d.join("model.stl");
                if p.is_file() {
                    return said(of_folder(&d), &p, name.into());
                }
            }
        }
        "print" => {
            let d = out.join(name);
            let Some(plan) = json_file(&d.join("plan.json")) else {
                return gone("print");
            };
            studio3d_prints::can_change(&plan)?;
            let source = text(at(&plan, "source"));
            let made = json_file(&d.join("origin.json"));
            let mut all: Vec<PathBuf> = fs::read_dir(&d)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect();
            all.retain(|p| {
                let n = p.file_name().unwrap_or_default().to_string_lossy();
                n.starts_with("source.") && n.matches('.').count() == 1
            });
            all.sort_unstable();
            all.extend([out.join("_uploads").join(&source), d.join("print.stl")]);
            if let Some(p) = all.iter().find(|p| p.is_file()) {
                return said(
                    made.filter(|m| !m.is_empty()).or_else(|| origin::of(p)),
                    p,
                    stem(&source),
                );
            }
        }
        _ => {}
    }
    gone("model")
}

/// The last version of a chat's model.
fn newest(d: &Path) -> PathBuf {
    let names = fs::read_dir(d).into_iter().flatten().flatten();
    let last = names
        .filter_map(|e| e.file_name().to_str()?.get(1..)?.parse::<u32>().ok())
        .max();
    last.map_or_else(|| d.into(), |n| d.join(format!("v{n}")))
}
