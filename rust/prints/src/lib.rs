//! My Prints: the list, its name and note, and hiding. Each print is a folder with a plan.json.

pub mod about;
pub mod designs;
pub mod origin;

use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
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
/// One person's prints.
#[derive(Clone, Debug)]
pub struct Desk {
    pub out: PathBuf,
    /// harness/studio3d, which holds the templates that come with the app
    pub data: PathBuf,
    /// whether it is the first account's, who also sees what was made outside the app
    pub main: bool,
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

/// One that came here sliced has no model to change.
pub fn can_change(plan: &Obj) -> Res<()> {
    if truthy(at(plan, "ready_sliced")) {
        return no(
            "this print was sliced before it came here, so it can only be printed as it is. To change it, add the model itself",
        );
    }
    Ok(())
}

/// Every print, newest first. `custom` says whether a print's model has settings to change.
pub fn listed(desk: &Desk, custom: &dyn Fn(Option<Obj>) -> Res<bool>) -> Res<Vec<Value>> {
    let mut all = Vec::new();
    let folders = match fs::read_dir(&desk.out) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(all), // someone new, with nothing yet
        found => found.map_err(broken)?,
    };
    for e in folders.flatten() {
        let folder = e.path();
        let plan = folder.join("plan.json");
        let (Some(mut p), Ok(made)) = (json_file(&plan), changed(&plan)) else {
            continue;
        };
        let said = about::read(&folder, &p);
        let custom = custom(json_file(&folder.join("origin.json")))?;
        p.shift_remove("dir");
        p.extend(said);
        p.insert("waiting".into(), waiting(&folder));
        p.insert("made".into(), json!(made));
        p.insert("hidden".into(), json!(hidden(&folder, made)));
        p.insert("adjustable".into(), json!(custom));
        all.push(Value::Object(p));
    }
    newest_first(&mut all);
    Ok(all)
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

/// The functions of this part by name, with their arguments by name. None: not one of ours.
pub fn call(name: &str, a: &Obj) -> Option<Res> {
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
        _ => return None,
    })
}
