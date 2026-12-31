//! My Prints: the list, a print's files, its name and note, and hiding. Each print is a folder with a plan.json.
//!
//! The web server's calls reach this through the Rust engine (`web`), the rest of the app through Python (`call`). The Python
//! in app/features/printing.py, app/features/designs.py and easy/about.py is the reference the tests compare against.
//! Getting a model ready, deleting (it waits for that) and printing are still Python.

pub mod about;
pub mod designs;
pub mod origin;

use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use studio3d_spools::{
    Fail, Res, must, no,
    py::{Obj, at, truthy},
};

/// The endings of the models this app prints.
pub const EXTS: [&str; 5] = [".stl", ".3mf", ".obj", ".ply", ".glb"];
/// How long a person has to answer a request to print, in seconds.
const TICKET_TTL: f64 = 30.0 * 60.0;
/// What a print's folder may hand out.
const JOB_FILES: [&str; 9] = [
    "print.stl",
    "part.stl",
    "fins.stl",
    "print.glb",
    "plate.3mf",
    "print.gcode.3mf",
    "bambu-settings.zip",
    "preview.png",
    "camera.jpg",
];

/// One person's prints.
#[derive(Clone, Debug)]
pub struct Desk {
    pub out: PathBuf,
    /// harness/studio3d, which holds the templates that come with the app
    pub data: PathBuf,
    /// whether it is the first account's, who also sees what was made outside the app
    pub main: bool,
}

pub enum Answer {
    Json(Value),
    /// a file, what kind it is, and the name to save it under
    File(PathBuf, &'static str, Option<String>),
    NotFound,
    /// it needs something that is still Python, so ask there
    Python,
}

fn broken(e: io::Error) -> Fail {
    Fail::Broken(e.to_string())
}

fn gone<T>(why: &str) -> Res<T> {
    Err(Fail::NoFile(why.into()))
}

pub fn json_file(path: &Path) -> Option<Obj> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn changed(path: &Path) -> io::Result<f64> {
    let d = fs::metadata(path)?
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(d.as_secs() as f64 + 1e-9 * f64::from(d.subsec_nanos()))
}

/// Hidden by a person. Making it again brings it back.
fn hidden(folder: &Path, made: f64) -> bool {
    changed(&folder.join(".hidden")).is_ok_and(|at| at >= made)
}

fn is_job(name: &str) -> bool {
    static NAME: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new("^[a-z0-9][a-z0-9_-]*$").ok());
    NAME.as_ref().is_some_and(|r| r.is_match(name))
}

impl Desk {
    fn job(&self, name: &str) -> Res<PathBuf> {
        if !is_job(name) {
            return no("unknown job");
        }
        let d = self.out.join(name);
        if d.is_dir() { Ok(d) } else { gone("unknown job") }
    }

    /// The only way a name sent by a browser becomes a path.
    fn upload(&self, name: &str) -> Res<PathBuf> {
        let name = plain_name(name);
        let p = self.out.join("_uploads").join(name);
        if !name.is_empty() && !name.contains('\0') && p.is_file() {
            return Ok(p);
        }
        gone("upload that file again")
    }
}

fn plain_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or("").trim_start_matches('.')
}

/// What to call a file someone sends.
pub fn upload_name(name: &str) -> Res<&str> {
    let name = plain_name(name);
    let lower = name.to_lowercase();
    if EXTS.iter().any(|e| lower.ends_with(e)) && !name.contains('\0') {
        return Ok(name);
    }
    no(format!("use one of {}", EXTS.join(", ")))
}

/// A print someone (often an agent) asked for, that a person has not answered yet.
fn waiting(job: &Path) -> Value {
    let open = || {
        let t = json_file(&job.join("ticket.json"))?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
        if truthy(t.get("approved")?) || now - t.get("made")?.as_f64()? > TICKET_TTL {
            return None;
        }
        let mut out = json!({"ticket": t.get("id")?, "printer": t.get("printer")?, "filament": at(&t, "filament")});
        for k in ["filaments", "warning"] {
            if truthy(at(&t, k)) {
                out[k] = t[k].clone();
            }
        }
        Some(out)
    };
    open().unwrap_or(Value::Null)
}

fn newest_first(all: &mut [Value]) {
    let made = |v: &Value| v["made"].as_f64().unwrap_or(0.0);
    all.sort_by(|a, b| made(b).total_cmp(&made(a)));
}

/// Every print, newest first. None: one was made with something only Python knows.
fn jobs(desk: &Desk) -> Res<Option<Vec<Value>>> {
    listed(desk, &|made| Ok(origin::custom(desk, made)))
}

/// The same, where `custom` says whether a print's model has settings to change.
pub fn listed(desk: &Desk, custom: &dyn Fn(Option<Obj>) -> Res<Option<bool>>) -> Res<Option<Vec<Value>>> {
    let mut all = Vec::new();
    let folders = match fs::read_dir(&desk.out) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Some(all)), // someone new, with nothing yet
        found => found.map_err(broken)?,
    };
    for e in folders.flatten() {
        let folder = e.path();
        let plan = folder.join("plan.json");
        let (Some(mut p), Ok(made)) = (json_file(&plan), changed(&plan)) else {
            continue;
        };
        let said = about::read(&folder, &p);
        let Some(custom) = custom(json_file(&folder.join("origin.json")))? else {
            return Ok(None);
        };
        p.shift_remove("dir");
        p.extend(said);
        p.insert("waiting".into(), waiting(&folder));
        p.insert("made".into(), json!(made));
        p.insert("hidden".into(), json!(hidden(&folder, made)));
        p.insert("adjustable".into(), json!(custom));
        all.push(Value::Object(p));
    }
    newest_first(&mut all);
    Ok(Some(all))
}

/// The folders a person picked: prints, and designs made by agents. All must exist, or nothing is touched.
pub fn picked(desk: &Desk, d: &Obj) -> Res<Vec<PathBuf>> {
    let names = |k: &str| {
        at(d, k)
            .as_array()
            .into_iter()
            .flatten()
            .map(|n| n.as_str().unwrap_or(""))
    };
    let mut all = names("jobs").map(|j| desk.job(j)).collect::<Res<Vec<_>>>()?;
    if !all.iter().all(|j| j.join("plan.json").is_file()) {
        return gone("that print is gone");
    }
    for n in names("designs") {
        all.push(designs::find(desk, n)?);
    }
    Ok(all)
}

pub fn hide(desk: &Desk, d: &Obj) -> Res {
    let folders = picked(desk, d)?;
    let set = |f: &Path| {
        let p = f.join(".hidden");
        if at(d, "on") == &Value::Bool(true) {
            return fs::File::create(p)?.set_modified(SystemTime::now() + Duration::from_secs(1));
        }
        match fs::remove_file(p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    };
    folders.iter().try_for_each(|f| set(f)).map_err(broken)?;
    Ok(json!({"changed": folders.len()}))
}

/// Name and note. Shared by the page and by agents.
pub fn edit(desk: &Desk, d: &Obj) -> Res {
    let job = must(d, "job")?;
    let folder = desk.job(job.as_str().unwrap_or(""))?;
    let mut out = Map::from_iter([("job".into(), job.clone())]);
    out.extend(about::write(&folder, at(d, "name"), at(d, "note"))?);
    Ok(Value::Object(out))
}

fn kind(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "stl" => "model/stl",
        "glb" => "model/gltf-binary",
        "3mf" => "model/3mf",
        "zip" => "application/zip",
        "png" => "image/png",
        "jpg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

fn file(desk: &Desk, path: &str, view: bool) -> Answer {
    let Some((job, name)) = path.split_once('/').filter(|(_, n)| JOB_FILES.contains(n)) else {
        return Answer::NotFound;
    };
    match desk.job(job).map(|d| d.join(name)) {
        Ok(p) if p.is_file() => {
            let show = view || matches!(kind(name), "image/png" | "image/jpeg");
            Answer::File(p, kind(name), (!show).then(|| format!("{job}-{name}")))
        }
        _ => Answer::NotFound,
    }
}

/// What the screens ask. None: not one of ours.
pub fn web(desk: &Desk, method: &str, path: &str, query: &HashMap<String, String>, d: &Obj) -> Option<Res<Answer>> {
    let q = |k: &str| query.get(k).map_or("", String::as_str);
    let listed = |name: &str, all: Option<Vec<Value>>| all.map_or(Answer::Python, |v| Answer::Json(json!({name: v})));
    if let Some(rest) = path.strip_prefix("/files/").filter(|_| method == "GET") {
        return Some(Ok(file(desk, rest, !q("view").is_empty())));
    }
    let answer = match (method, path) {
        ("GET", "/api/jobs") => jobs(desk).map(|all| listed("jobs", all)),
        ("GET", "/api/designs") => Ok(listed("designs", Some(designs::all(desk)))),
        ("GET", "/api/designs/picture") => designs::find(desk, q("id"))
            .and_then(|d| designs::picture(&d))
            .map(|p| Answer::File(p, "image/png", None)),
        ("GET", "/api/upload") => desk
            .upload(q("name"))
            .map(|p| Answer::File(p, "application/octet-stream", None)),
        ("POST", "/api/jobs/hide") => hide(desk, d).map(Answer::Json),
        ("POST", "/api/job/edit") => edit(desk, d).map(Answer::Json),
        _ => return None,
    };
    Some(answer.map_err(|e| match e {
        Fail::Missing(what) => Fail::Value(format!("missing '{what}'")),
        e => e,
    }))
}

/// The Python functions by name, with their arguments by name. None: not one of ours.
pub fn call(data: &Path, name: &str, a: &Obj) -> Option<Res> {
    let folder = |k: &str| PathBuf::from(at(a, k).as_str().unwrap_or(""));
    Some(match name {
        "about.read" => {
            let job = folder("job_dir");
            let given = at(a, "plan").as_object().cloned();
            match given.or_else(|| json_file(&job.join("plan.json"))) {
                Some(p) => Ok(Value::Object(about::read(&job, &p))),
                None => gone("that print is gone"),
            }
        }
        "about.write" => about::write(&folder("job_dir"), at(a, "name"), at(a, "note")).map(Value::Object),
        // null: ask Python
        "printing.listed" => {
            let desk = Desk {
                out: folder("out"),
                data: data.into(),
                main: false,
            };
            jobs(&desk).map(|all| json!(all))
        }
        _ => return None,
    })
}
