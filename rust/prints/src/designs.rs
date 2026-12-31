//! Models made outside the app, by an agent or `studio3d gen-script`, ready to print.

use crate::{Desk, changed, gone, hidden, json_file, newest_first};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
use studio3d_spools::{
    Res,
    py::{Obj, truthy},
};

pub fn roots(desk: &Desk) -> Vec<PathBuf> {
    let mut all = vec![desk.out.join("_builds"), desk.out.join("_designs")];
    if desk.main
        && let Some(root) = desk.data.ancestors().nth(2)
    {
        all.push(root.join("output"));
    }
    all
}

pub fn find(desk: &Desk, name: &str) -> Res<PathBuf> {
    let mut letters = name.bytes();
    let fine = letters.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && letters.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if fine {
        for r in roots(desk) {
            let d = r.join(name);
            if d.join("report.json").is_file() || d.join("design.json").is_file() {
                return Ok(d);
            }
        }
        if let Some(d) = project(desk, name) {
            return Ok(d);
        }
    }
    gone("that design is gone")
}

/// The newest version of a model an agent built with build_model and friends. The chat's own are found in the chat.
fn project(desk: &Desk, name: &str) -> Option<PathBuf> {
    let d = desk.out.join("_maker").join(name);
    if !d.join("agent.json").is_file() {
        return None;
    }
    let number = |e: fs::DirEntry| e.file_name().to_str()?.strip_prefix('v')?.parse::<u64>().ok();
    let newest = fs::read_dir(&d)
        .ok()?
        .flatten()
        .filter_map(number)
        .filter(|n| d.join(format!("v{n}")).join("info.json").is_file())
        .max()?;
    Some(d.join(format!("v{newest}")))
}

fn names(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    all.filter_map(|e| e.file_name().into_string().ok()).collect()
}

/// Whether it is ready, and what is wrong with it. A design tool writes design.json, a chat info.json, everything else report.json.
pub fn report(d: &Path) -> Option<(bool, Value)> {
    if d.join("design.json").is_file() {
        return Some((true, json_file(&d.join("design.json"))?.get("warnings")?.clone()));
    }
    if d.join("info.json").is_file() {
        let info = json_file(&d.join("info.json"))?;
        let check = info.get("check")?.as_object()?;
        return Some((truthy(check.get("ready")?), check.get("problems")?.clone()));
    }
    let r = json_file(&d.join("report.json"))?;
    let issues = r.get("issues").cloned().unwrap_or_else(|| json!([]));
    Some((r.get("print_ready").is_some_and(truthy), issues))
}

pub fn thumb(d: &Path) -> Option<PathBuf> {
    ["thumb.png", "preview.png"]
        .map(|n| d.join(n))
        .into_iter()
        .find(|p| p.is_file())
}

pub fn picture(d: &Path) -> Res<PathBuf> {
    thumb(d).map_or_else(|| gone("it has no picture"), Ok)
}

pub fn all(desk: &Desk) -> Vec<Value> {
    with_more(desk, &|_| None)
}

/// The same, with what `more` knows of each.
pub fn with_more(desk: &Desk, more: &dyn Fn(&Path) -> Option<Obj>) -> Vec<Value> {
    let mut folders = Vec::new();
    for (i, r) in roots(desk).iter().enumerate() {
        // the app deletes only what is in its own work folder, never the repository's output
        folders.extend(names(r).into_iter().map(|n| (r.join(&n), n, i < 2)));
    }
    let maker = names(&desk.out.join("_maker")).into_iter();
    folders.extend(maker.filter_map(|n| Some((project(desk, &n)?, n, false))));

    let (mut out, mut had) = (Vec::new(), HashSet::new());
    for (d, name, removable) in folders {
        let (Some((ready, issues)), Ok(made)) = (report(&d), changed(&d.join("model.stl"))) else {
            continue;
        };
        if had.insert(name.clone()) {
            let mut one = json!({"hidden": hidden(&d, made), "removable": removable, "id": name, "ready": ready, "issues": issues,
                                 "made": made, "picture": thumb(&d).is_some()});
            for (k, v) in more(&d).into_iter().flatten() {
                one[k] = v;
            }
            out.push(one);
        }
    }
    newest_first(&mut out);
    out
}
