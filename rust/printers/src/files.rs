//! What is on a printer's own storage: prints, timelapses and camera recordings.

use crate::{
    ftp,
    link::{Link, Printer},
    saved::refuse,
};
use serde_json::{Value, json};
use studio3d_spools::{Res, no, py::text};

/// Where printers keep things, and what each place is for.
const PLACES: [(&str, &str); 4] = [
    ("/", "print"),
    ("/cache/", "print"),
    ("/timelapse/", "timelapse"),
    ("/ipcam/", "recording"),
];

fn kind(name: &str) -> Option<&'static str> {
    let end = name.rsplit_once('.')?.1.to_lowercase();
    match end.as_str() {
        "3mf" | "gcode" => Some("print"),
        "mp4" | "avi" => Some("video"),
        _ => None,
    }
}

/// {files: [{path, name, kind, size, time}]}: kind is print, timelapse or recording, time is in the printer's own words.
pub fn list(l: &Link) -> Res {
    let folders = PLACES.map(|(f, _)| f);
    let all = ftp::list(l.printer(), &folders).or_else(refuse)?;
    let mut out = vec![];
    for ((folder, what), found) in PLACES.iter().zip(all) {
        for (name, size, time) in found {
            let fits = kind(&name).is_some_and(|k| (k == "print") == (*what == "print"));
            if fits && !name.starts_with('.') {
                out.push(
                    json!({"path": format!("{folder}{name}"), "name": name, "kind": what, "size": size, "time": time}),
                );
            }
        }
    }
    Ok(json!({"files": out}))
}

/// A path that came from the list, and nothing else on the printer.
fn known(path: &Value) -> Res<String> {
    let path = text(path);
    let good = PLACES.iter().any(|(f, _)| {
        path.strip_prefix(f).is_some_and(|n| {
            !n.contains(['/', '\\']) && !n.contains(char::is_control) && !n.starts_with('.') && kind(n).is_some()
        })
    });
    if good {
        Ok(path)
    } else {
        no("that is not a file on the printer")
    }
}

/// A file's name, its size, and what hands over the next piece of it.
pub type Opened = (String, u64, Box<dyn FnMut() -> Option<Vec<u8>> + Send>);

pub fn open(p: &Printer, path: &Value) -> Res<Opened> {
    let path = known(path)?;
    let (size, next) = ftp::fetch(p, &path).or_else(refuse)?;
    let name = path.rsplit('/').next().unwrap_or_default().to_string();
    Ok((name, size, Box::new(next)))
}

pub fn delete(l: &Link, paths: &Value) -> Res {
    let all = paths
        .as_array()
        .into_iter()
        .flatten()
        .map(known)
        .collect::<Res<Vec<_>>>()?;
    if all.is_empty() {
        return no("choose the files to delete");
    }
    let s = l.summary();
    // the printer reads a print from there while it runs
    if s["busy"] == true && all.iter().any(|p| kind(p) == Some("print")) {
        return refuse("The printer is busy. Delete prints when it is done.");
    }
    ftp::delete(l.printer(), &all).or_else(refuse)?;
    Ok(json!({"deleted": all.len()}))
}
