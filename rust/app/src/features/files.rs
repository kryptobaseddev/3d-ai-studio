//! Files in the app: models, pictures and zips a person or an agent sent.

use super::word;
use crate::{
    Desk,
    agents::{Call, Out},
    each, ending, file_name, json_file, now,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Write,
};
use studio3d_find::Part;
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, at, or_text},
};

const SMALL: usize = 12 << 20;

/// What the files end with that a tool can use.
fn kinds(desk: &Desk) -> Vec<String> {
    let d = json_file(&desk.ctx().data.join("app/tools.json")).unwrap_or_default();
    each(&d["files"]).map(or_text).collect()
}

/// Keeps a file. Its name in the app may differ, if another file already has it.
fn keep(desk: &Desk, name: &str, body: &[u8]) -> Res {
    if body.is_empty() {
        return no("that file is empty");
    }
    if ending(name) == ".zip" {
        let card = super::find::added(desk, name, body)?;
        return Ok(json!({"zip": card["file"], "holds": card["inside"], "next": "find_import with this zip"}));
    }
    let base = file_name(name);
    let (base, ext) = (base.trim_start_matches('.'), ending(name));
    let stem: String = crate::stem(base)
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_ ".contains(c) {
                c
            } else {
                '-'
            }
        })
        .take(80)
        .collect();
    let stem = Some(stem.trim()).filter(|s| !s.is_empty()).unwrap_or("file");
    for n in 1..1000 {
        let to = if n > 1 {
            format!("{stem}-{n}{ext}")
        } else {
            format!("{stem}{ext}")
        };
        let path = desk.uploads.join(&to);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(body)?;
                return Ok(json!({"file": to}));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if fs::read(&path)? == body {
                    return Ok(json!({"file": to}));
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    no("too many files with that name")
}

fn send(c: &Call, a: &Obj) -> Res {
    let name = word(a, "name", "");
    let kinds = kinds(&c.desk);
    let end = ending(&name);
    if end != ".zip" && !kinds.contains(&end) {
        return no(format!("use one of {} or .zip", kinds.join(", ")));
    }
    if let Some(text) = at(a, "content_base64").as_str() {
        if text.len() > SMALL * 4 / 3 {
            return no(
                "that is too big to send this way. Call this without content_base64 and use the address it gives",
            );
        }
        let body = STANDARD.decode(text);
        let body = body.map_err(|_| Fail::Value("content_base64 is not base64".into()))?;
        return keep(&c.desk, &name, &body);
    }
    if c.local {
        return keep(&c.desk, &file_name(&name), &fs::read(c.file(&name)?)?);
    }
    let desk = c.desk.clone();
    let to = c.expect(&file_name(&name), move |n, body| keep(&desk, n, body));
    Ok(
        json!({"send_to": to, "command": format!("curl -T PATH_TO_THE_FILE {to}"),
              "next": "The answer holds `file`, the name to give other tools. The address works once, for an hour."}),
    )
}

fn list(c: &Call) -> Res {
    let kinds = kinds(&c.desk);
    let mut all: Vec<(f64, String, u64)> = fs::read_dir(&c.desk.uploads)?
        .flatten()
        .filter_map(|e| {
            let (name, m) = (e.file_name().into_string().ok()?, e.metadata().ok()?);
            let made = m.modified().ok()?.elapsed().map_or(0.0, |d| d.as_secs_f64());
            (m.is_file() && kinds.contains(&ending(&name))).then(|| (now() - made, name, m.len()))
        })
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let show = |(made, name, size): &(f64, String, u64)| json!({"file": name, "bytes": size, "made": made});
    Ok(json!({"files": all.iter().take(100).map(show).collect::<Vec<Value>>()}))
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let done = match name {
        "file_send" => send(c, a),
        "files_list" => list(c),
        "file_get" => {
            let file = word(a, "file", "");
            c.file(&file).and_then(|p| {
                Ok(json!({"file": file, "bytes": fs::metadata(&p)?.len(), "link": c.link(&p, &file_name(&p))}))
            })
        }
        _ => return None,
    };
    Some(done.map(Out::Data))
}

/// A body on its way to a folder, as finding models keeps one.
pub fn part(folder: &std::path::Path, body: &[u8]) -> Res<Part> {
    let mut p = Part::new(folder)?;
    p.write_all(body)?;
    Ok(p)
}
