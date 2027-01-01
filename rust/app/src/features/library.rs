//! Folders of the computer or NAS the app may read: models to print, and models and templates to bring into the library.
//!
//! STUDIO3D_MODELS and STUDIO3D_TEMPLATES name them. In Docker they are where compose.yaml mounts the NAS's own folders, and
//! STUDIO3D_MODELS_NAME and so on carry the names people know them by.

use super::{all_in, word};
use crate::{
    App, Desk, Request, Said,
    agents::{Call, Out},
    file_name, gone, hold, json_file, some,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, UNIX_EPOCH},
};
use studio3d_prints::EXTS;
use studio3d_spools::{
    Res, keep,
    py::{Obj, truthy},
};

/// More files than this, or seconds, and the rest is not looked at.
const MOST: usize = 20_000;
const SECONDS: Duration = Duration::from_secs(4);
const SHOWN: usize = 200;
const WAITING: usize = 5000;
const KINDS: [&str; 2] = ["models", "templates"];

fn set(kind: &str, more: &str) -> Option<String> {
    env::var(format!("STUDIO3D_{}{more}", kind.to_uppercase())).ok()
}

fn full(v: Option<String>) -> Option<String> {
    v.filter(|v| !v.is_empty())
}

/// The folder's path, or None when nobody chose one: Docker always mounts something, so there an empty name means unset.
fn chosen(kind: &str) -> Option<PathBuf> {
    if set(kind, "_NAME").is_some_and(|n| n.is_empty()) {
        return None;
    }
    full(set(kind, "")).map(PathBuf::from)
}

fn readable(d: &Path) -> bool {
    d.is_dir() && fs::read_dir(d).is_ok()
}

fn root(kind: &str) -> Option<PathBuf> {
    fs::canonicalize(chosen(kind)?).ok().filter(|d| readable(d))
}

/// A NAS's own thumbnails, recycle bin and hidden folders.
fn skip(name: &str) -> bool {
    name.starts_with(['@', '#', '.', '$'])
}

fn model(name: &str) -> bool {
    let name = name.to_lowercase();
    EXTS.iter().any(|e| name.ends_with(e)) && !name.ends_with(".gcode.3mf")
}

/// Also what the library takes in besides models.
fn wanted(name: &str) -> bool {
    let small = name.to_lowercase();
    model(name) || small.ends_with(".template") || small.ends_with(".zip")
}

struct Found {
    /// below the folder
    path: String,
    name: String,
    folder: String,
    size: u64,
    modified: f64,
}

/// The files there, and whether all of them were looked at.
fn walk(top: &Path, seen: &mut usize, end: Instant, fits: &dyn Fn(&str) -> bool) -> (Vec<Found>, bool) {
    let (mut out, mut left) = (vec![], vec![top.to_path_buf()]);
    while let Some(d) = left.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let (Ok(name), Ok(kind)) = (e.file_name().into_string(), e.file_type()) else {
                continue;
            };
            if kind.is_dir() {
                if !skip(&name) {
                    left.push(e.path());
                }
                continue;
            }
            *seen += 1;
            let path = e.path();
            let (true, true, Ok(m), Ok(below)) = (
                kind.is_file() && !skip(&name),
                fits(&name),
                e.metadata(),
                path.strip_prefix(top),
            ) else {
                continue;
            };
            let words = |p: &Path| p.to_string_lossy().into_owned();
            let since = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            out.push(Found {
                folder: below.parent().map(words).unwrap_or_default(),
                path: words(below),
                name,
                size: m.len(),
                modified: since.map_or(0.0, |s| s.as_secs_f64()),
            });
        }
        if *seen > MOST || Instant::now() > end {
            return (out, left.is_empty());
        }
    }
    (out, true)
}

/// Model files in the folder and the folders inside it, newest first.
fn models(query: &str) -> Value {
    let Some(top) = root("models") else {
        return json!({"connected": false, "files": [], "more": 0});
    };
    let (mut all, _) = walk(&top, &mut 0, Instant::now() + SECONDS, &model);
    all.retain(|f| all_in(query, &f.path));
    all.sort_by(|a, b| b.modified.total_cmp(&a.modified));
    let show =
        |f: &Found| json!({"path": f.path, "name": f.name, "folder": f.folder, "size": f.size, "modified": f.modified});
    json!({"connected": true, "files": all.iter().take(SHOWN).map(show).collect::<Vec<_>>(), "more": all.len().saturating_sub(SHOWN)})
}

/// The full path of one file in a connected folder, or an error: nothing outside it can be reached.
pub fn inside(kind: &str, path: &str) -> Res<PathBuf> {
    let top = KINDS.contains(&kind).then(|| root(kind)).flatten();
    let there = top.and_then(|top| fs::canonicalize(top.join(path)).ok().filter(|f| f.starts_with(&top)));
    match there.filter(|f| f.is_file() && wanted(&file_name(f))) {
        Some(f) => Ok(f),
        None => gone("that file isn't in the folder any more"),
    }
}

/// Copies one into the app's own files, so a print keeps working when the folder changes.
fn take(desk: &Desk, path: &str) -> Res {
    let file = inside("models", path).ok().filter(|f| model(&file_name(f)));
    match file {
        Some(f) => Ok(json!({"upload": studio3d_find::inbox::bring_in(&f, None, &desk.uploads)?})),
        None => gone("that model isn't in the folder any more"),
    }
}

// ---- what was brought into the library

static TAKING: Mutex<()> = Mutex::new(());

fn taken_file(app: &App) -> PathBuf {
    app.ctx.config.join("folder-taken.json")
}

fn taken(app: &App) -> Obj {
    match json_file(&taken_file(app)) {
        Some(Value::Object(d)) => d,
        _ => Obj::new(),
    }
}

fn key(size: u64, modified: f64) -> String {
    format!("{size}-{}", modified as i64)
}

/// Remembers that a file was brought in, or why it couldn't be, until it changes.
pub fn took(app: &App, kind: &str, path: &str, why: Option<&str>) -> Res<()> {
    let m = inside(kind, path)?.metadata()?;
    let since = m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    let _one = hold(&TAKING);
    let mut d = taken(app);
    d.insert(
        format!("{kind}/{path}"),
        json!({"file": key(m.len(), since.as_secs_f64()), "why": why}),
    );
    keep::write(&taken_file(app), Value::from(d).to_string(), keep::USUAL)?;
    Ok(())
}

/// Files in the connected folders that are not in the library yet. Nothing is taken in until the admin says so.
pub fn waiting(app: &App) -> Value {
    let (done, mut seen, end, mut whole) = (taken(app), 0, Instant::now() + SECONDS, true);
    let places: Vec<(&str, PathBuf)> = KINDS.iter().filter_map(|k| Some((*k, root(k)?))).collect();
    let mut all = vec![];
    for (kind, top) in &places {
        let (found, every) = walk(top, &mut seen, end, &wanted);
        whole &= every;
        for f in found {
            let was = done.get(&format!("{kind}/{}", f.path)).cloned().unwrap_or_default();
            let same = was["file"] == key(f.size, f.modified);
            if same && !truthy(&was["why"]) {
                continue;
            }
            let why = if same { was["why"].clone() } else { Value::Null };
            all.push(
                json!({"place": kind, "path": f.path, "name": f.name, "folder": f.folder, "size": f.size, "why": why}),
            );
        }
    }
    let small = |x: &Value, k: &str| some(x, k).unwrap_or_default().to_lowercase();
    all.sort_by_cached_key(|x| (small(x, "folder"), small(x, "name")));
    let names: Vec<Value> = places
        .iter()
        .map(|(k, p)| json!({"id": k, "name": full(set(k, "_NAME")).unwrap_or_else(|| p.display().to_string())}))
        .collect();
    let more = all.len().saturating_sub(WAITING);
    all.truncate(WAITING);
    json!({"places": names, "files": all, "more": more, "whole": whole})
}

/// Bytes free where this folder is.
pub fn free(d: &Path) -> Option<u64> {
    let s = rustix::fs::statvfs(d).ok()?;
    Some(s.f_bavail * s.f_frsize)
}

fn writable(d: &Path) -> bool {
    rustix::fs::access(d, rustix::fs::Access::WRITE_OK).is_ok()
}

/// Where things are kept, and if those places can be used.
fn storage(desk: &Desk) -> Value {
    let one = |kind: &str, path: Option<PathBuf>| {
        let there = path.as_deref().filter(|p| readable(p));
        let ready = there.is_some_and(|p| kind != "data" || writable(p));
        let name = full(set(kind, "_NAME")).or_else(|| path.as_ref().map(|p| p.display().to_string()));
        json!({"id": kind, "set": path.is_some(), "name": name, "ready": ready, "free": there.and_then(free)})
    };
    json!({"places": [one("data", Some(desk.out.clone())), one("models", chosen("models")), one("templates", chosen("templates"))]})
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let desk = &r.desk;
    Some(match (asked, private) {
        ("GET /api/library", false) => Ok(models(r.q("q")).into()),
        ("POST /api/library/use", false) => r
            .json()
            .and_then(|d| take(desk, some(&d, "path").unwrap_or_default()))
            .map(Into::into),
        ("GET /api/storage", false) => Ok(storage(desk).into()),
        _ => return None,
    })
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    Some(match name {
        "library_models" => Ok(models(&word(a, "query", "")).into()),
        "library_use" => take(&c.desk, &word(a, "path", "")).map(Into::into),
        _ => return None,
    })
}
