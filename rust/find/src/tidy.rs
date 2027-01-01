//! Clearing out files that came in and are not needed any more.
//!
//! Two kinds: files still waiting in _find/added and 3D files attached to a chat, and models in _uploads that nothing in the app mentions.
//! The first are cleared by themselves after STUDIO3D_KEEP_DAYS days (30; 0 turns it off). The second go only when a person presses Clear,
//! because someone may still want them. Nothing from the last day is ever touched.

use crate::EXTS;
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use studio3d_spools::{Res, py::ascii_json};

const BESIDE: [&str; 2] = [".as-is", ".origin"];
const TEXT: [&str; 4] = [".json", ".jsonl", ".template", ".yaml"];

/// The plain files in a folder that weren't touched for this many seconds.
fn old(folder: &Path, than: f64) -> Vec<(String, PathBuf)> {
    let Ok(all) = fs::read_dir(folder) else { return vec![] };
    let before = SystemTime::now() - Duration::try_from_secs_f64(than).unwrap_or_default();
    all.flatten()
        .filter(|e| {
            e.metadata()
                .is_ok_and(|m| m.is_file() && m.modified().is_ok_and(|t| t < before))
        })
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect()
}

pub fn waiting(out: &Path, than: f64) -> Vec<PathBuf> {
    let mut found = old(&out.join("_find/added"), than);
    let model = |n: &str| EXTS.iter().any(|e| n.ends_with(e)) || n.ends_with(".zip");
    found.extend(
        old(&out.join("_maker/_attached"), than)
            .into_iter()
            .filter(|(n, _)| model(&n.to_lowercase())),
    );
    found.extend(
        old(&out.join("_uploads"), than)
            .into_iter()
            .filter(|(n, _)| n.starts_with(".part-")),
    );
    found.into_iter().map(|(_, p)| p).collect()
}

/// Models no print, plate, design or chat mentions. Reads every note the app keeps, so a new kind of note counts too.
/// A note that can't be read stops it: it might be the one that mentions a model.
pub fn unused(out: &Path, config: &Path, than: f64) -> Res<Vec<PathBuf>> {
    let mut left = old(&out.join("_uploads"), than);
    left.retain(|(n, _)| !n.starts_with('.') && !BESIDE.iter().any(|b| n.ends_with(b)));
    let skip = ["_people", "_uploads", "_find"].map(|n| out.join(n));
    let mut todo = vec![out.to_path_buf(), config.to_path_buf()];
    while let Some(d) = todo.pop() {
        if left.is_empty() {
            break;
        }
        let Ok(all) = fs::read_dir(&d) else { continue };
        for e in all.flatten() {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if !skip.contains(&p) {
                    todo.push(p);
                }
            } else if TEXT.iter().any(|t| name.ends_with(t)) && !p.is_dir() {
                let text = match fs::read(&p) {
                    Ok(b) => String::from_utf8_lossy(&b).into_owned(),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(crate::broken(e)),
                };
                left.retain(|(n, _)| {
                    let n = Value::from(n.as_str());
                    let ways = [n.to_string(), ascii_json(&n)];
                    !text.contains(n.as_str().unwrap_or_default())
                        && !ways.iter().any(|w| text.contains(&w[1..w.len() - 1]))
                });
            }
        }
    }
    let mut gone = vec![];
    for (name, path) in left {
        let beside = BESIDE.iter().map(|b| path.with_file_name(format!("{name}{b}")));
        let more = beside
            .chain([out.join("_find/sources").join(format!("{name}.json"))])
            .filter(|p| p.is_file());
        let more: Vec<_> = more.collect();
        gone.push(path);
        gone.extend(more);
    }
    Ok(gone)
}
