//! What a person calls a print, and what they noted about it. Kept beside plan.json, so making the print again keeps it.

use crate::{broken, gone, json_file};
use regex::Regex;
use serde_json::Value;
use std::{path::Path, sync::LazyLock};
use studio3d_spools::{
    Res, keep, no,
    py::{Obj, at, or_text, text, truthy},
};

const FILE: &str = "about.json";
/// names that say nothing
const DULL: [&str; 9] = [
    "model", "print", "part", "object", "mesh", "untitled", "output", "file", "scene",
];

fn dull(name: &str) -> bool {
    DULL.contains(&name.to_lowercase().as_str())
}

/// 'phone_stand-v2.stl' as a person would say it.
pub fn plain(file: &str) -> String {
    static END: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\.(gcode\.)?[A-Za-z0-9]{2,4}$").ok());
    let name = file.rsplit('/').next().unwrap_or("");
    let stem = END
        .as_ref()
        .and_then(|r| r.find(name))
        .map_or(name, |m| &name[..m.start()]);
    let mut said = String::new();
    for c in stem.chars() {
        match c {
            '_' | '+' if said.ends_with('\0') => {}
            '_' | '+' => said.push('\0'), // one space for a row of them
            c => said.push(c),
        }
    }
    let said = said.replace('\0', " ");
    match (said.trim(), stem) {
        ("", "") => "Print".into(),
        ("", stem) => stem.into(),
        (said, _) => said.into(),
    }
}

/// The name to start with. A file called model.stl is named after its folder, if that says more.
pub fn first_name(path: &Path, name: Option<&str>) -> String {
    const NO_NAME: [&str; 5] = ["downloads", "desktop", "documents", "easy", "tmp"];
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        return plain(name).replace('-', " ");
    }
    let said = plain(&path.to_string_lossy());
    let folder = path
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy();
    let word = folder
        .as_bytes()
        .windows(3)
        .any(|w| w.iter().all(u8::is_ascii_alphabetic));
    let named = folder.chars().next().is_some_and(char::is_alphanumeric);
    if dull(&said) && word && named && !dull(&folder) && !NO_NAME.contains(&folder.to_lowercase().as_str()) {
        return plain(&folder).replace('-', " ");
    }
    said
}

/// The name a print had. One called only 'model' takes its folder's name, if that says more.
pub fn kept_name(folder: &str, plan: &Obj) -> String {
    let name = at(plan, "name");
    let source = at(plan, "source");
    let said = if truthy(name) {
        text(name)
    } else {
        plain(&if truthy(source) { text(source) } else { folder.into() })
    };
    if dull(&said) && !dull(folder) {
        plain(folder).replace('-', " ")
    } else {
        said
    }
}

/// {name, note}
pub fn read(job: &Path, plan: &Obj) -> Obj {
    let d = json_file(&job.join(FILE)).unwrap_or_default();
    let folder = job.file_name().unwrap_or_default().to_string_lossy();
    let name = at(&d, "name");
    let name = if truthy(name) {
        name.clone()
    } else {
        kept_name(&folder, plan).into()
    };
    Obj::from_iter([("name".into(), name), ("note".into(), or_text(at(&d, "note")).into())])
}

/// Leave out what should stay. The folder, and so the print's address, never changes.
pub fn write(job: &Path, name: &Value, note: &Value) -> Res<Obj> {
    let Some(plan) = json_file(&job.join("plan.json")) else {
        return gone("that print is gone");
    };
    let mut now = read(job, &plan);
    if !name.is_null() {
        let name = text(name).split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() || name.chars().count() > 80 {
            return no("give it a name of 1 to 80 letters");
        }
        now.insert("name".into(), name.into());
    }
    if !note.is_null() {
        let note = text(note);
        if note.chars().count() > 2000 {
            return no("keep the note under 2000 letters");
        }
        now.insert("note".into(), note.trim().into());
    }
    keep::write(&job.join(FILE), Value::Object(now.clone()).to_string(), keep::USUAL).map_err(broken)?;
    Ok(now)
}
