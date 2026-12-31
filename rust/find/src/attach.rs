//! Files a person puts in a chat, and models found on other sites (maker/incoming.py).
//!
//! A model goes where every other model goes, `_uploads/NAME`, and `_attached/ID.json` points to it. A zip with several
//! models waits in Find's folder until one is chosen.

use crate::{Place, broken, inbox::Part};
use regex::bytes::Regex;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};
use studio3d_spools::{Fail, Res, keep, no, py::ascii_json};
use zip::ZipArchive;

const GONE: &str = "that file was cleared away; ask the person to add it again";
const SHOWN: usize = 40;

fn out(root: &Path) -> PathBuf {
    root.parent().unwrap_or(root).to_path_buf()
}

fn place(root: &Path) -> Place {
    Place::new(&out(root), None)
}

pub fn point(root: &Path, d: &Value) -> Res {
    let folder = root.join("_attached");
    let id = uuid::Uuid::new_v4().simple().to_string()[20..].to_string();
    fs::create_dir_all(&folder)
        .and_then(|()| keep::write(&folder.join(format!("{id}.json")), d.to_string(), keep::USUAL))
        .map_err(broken)?;
    let several = d["inside"].as_array().is_some_and(|a| !a.is_empty());
    Ok(json!({"attachment": id, "kind": if several { "zip" } else { "model" }, "name": d["name"]}))
}

/// A model or a zip of them, from the person's device. `from` holds what they sent and is used up.
pub fn take(root: &Path, name: &str, from: &Path) -> Res {
    let place = place(root);
    let mut part = Part::new(&place.added).map_err(broken)?;
    io::copy(&mut File::open(from).map_err(broken)?, &mut part).map_err(broken)?;
    let card = crate::add(&place, name, part)?;
    let short: String = name.chars().take(120).collect();
    if card["inside"].as_array().is_some_and(|a| a.len() > 1) {
        return point(
            root,
            &json!({"name": short, "zip": card["file"], "inside": card["inside"]}),
        );
    }
    let file = card["file"].as_str().unwrap_or_default();
    let upload = crate::take(&place, "added", file, None, "")?["upload"].take();
    fs::remove_file(place.added.join(file)).map_err(broken)?; // one copy is enough
    point(root, &json!({"name": short, "upload": upload}))
}

/// A model the app already keeps, such as one from the Library.
pub fn have(root: &Path, name: &str) -> Res {
    let path = upload(root, name)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    point(root, &json!({"name": name, "upload": name}))
}

fn upload(root: &Path, name: &str) -> Res<PathBuf> {
    let name = name.rsplit('/').next().unwrap_or_default().trim_start_matches('.');
    let path = out(root).join("_uploads").join(name);
    if name.is_empty() || !path.is_file() {
        return no(GONE);
    }
    Ok(path)
}

/// What an attached model is, or nothing for a photo.
pub fn read(root: &Path, id: &str) -> Res<Option<Value>> {
    if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return no(format!("no attachment {}", studio3d_spools::py::repr(&id.into())));
    }
    match fs::read(root.join("_attached").join(format!("{id}.json"))) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| Fail::Value(e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(broken(e)),
    }
}

fn first(inside: &Value) -> Value {
    inside
        .as_array()
        .map(|a| a.iter().take(SHOWN).cloned().collect())
        .unwrap_or_default()
}

pub fn path(root: &Path, d: &Value, inside: Option<&str>) -> Res<PathBuf> {
    let Some(zip) = d["zip"].as_str() else {
        return upload(root, d["upload"].as_str().unwrap_or_default());
    };
    let known = d["inside"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| inside.is_some_and(|i| x == i)));
    if !known {
        let all = studio3d_spools::py::repr(&first(&d["inside"]));
        return no(format!("that zip holds several models; give `inside`, one of {all}"));
    }
    match crate::take(&place(root), "added", zip, inside, "") {
        Ok(r) => upload(root, r["upload"].as_str().unwrap_or_default()),
        Err(Fail::NoFile(_)) => no(GONE),
        Err(e) => Err(e),
    }
}

/// One line for Claude. Names come from strangers, so they are quoted and short.
pub fn said(root: &Path, id: &str) -> Res<String> {
    let Some(d) = read(root, id)? else {
        let photo = root.join("_attached").join(format!("{id}.jpg")).is_file();
        return Ok(format!(
            "Attached {}, id {id}.",
            if photo { "photo" } else { "3D file" }
        ));
    };
    let name = ascii_json(&d["name"]);
    if let Some(n) = d["inside"].as_array().map(Vec::len).filter(|n| *n > 0) {
        let more = if n > SHOWN {
            format!(" and {} more", n - SHOWN)
        } else {
            String::new()
        };
        let all = ascii_json(&first(&d["inside"]));
        return Ok(format!("Attached zip {name}, id {id}, with {n} models: {all}{more}."));
    }
    let upload = d["upload"].as_str().unwrap_or_default();
    let credit = credit(&out(root), upload);
    let credit = if credit.as_object().is_none_or(|c| c.is_empty()) {
        String::new()
    } else {
        format!(" Its credit: {}.", ascii_json(&credit))
    };
    let source = ascii_json(&format!("file:{upload}").into());
    Ok(format!("Attached 3D file {name}, id {id}, source {source}.{credit}"))
}

/// Whose model it is, when that is known. A title alone is no credit.
pub fn credit(out: &Path, upload: &str) -> Value {
    let s = Place::new(out, None).source(upload);
    let known = [
        ("creator", &s["creator"]),
        ("site", &s["site"]),
        ("page", &s["page"]),
        ("license", &s["licence"]["plain"]),
    ];
    let there = |v: &Value| studio3d_spools::py::truthy(v);
    if !known.iter().any(|(_, v)| there(v)) {
        return json!({});
    }
    let all = [("title", &s["title"])].into_iter().chain(known);
    Value::Object(
        all.filter(|(_, v)| there(v))
            .map(|(k, v)| (k.into(), v.clone()))
            .collect(),
    )
}

/// What is lost when a 3MF becomes one plain shape. Only looks; it doesn't build anything.
pub fn about_3mf(path: &Path) -> Option<String> {
    if !path.to_string_lossy().to_lowercase().ends_with(".3mf") {
        return None;
    }
    let mut z = ZipArchive::new(io::BufReader::new(File::open(path).ok()?)).ok()?;
    let re = |s: &str| Regex::new(s).ok();
    let (slot, paint, item) = (
        re(r#"key="extruder"\s+value="(\d+)""#)?,
        re(r#"(paint_color|mmu_segmentation)="[^"]"#)?,
        re(r"<item\b")?,
    );
    let mut colors: HashSet<Vec<u8>> = HashSet::new();
    if let Ok(mut f) = z.by_name("Metadata/model_settings.config") {
        let mut b = vec![];
        f.by_ref().take(64 << 20).read_to_end(&mut b).ok()?;
        colors.extend(slot.captures_iter(&b).map(|c| c[1].to_vec()));
    }
    let (mut painted, mut objects) = (false, 0);
    let names: Vec<String> = z.file_names().flatten().map(String::from).collect();
    for n in names.iter().filter(|n| n.to_lowercase().ends_with(".model")) {
        let mut f = z.by_name(n).ok()?;
        let main = n.eq_ignore_ascii_case("3d/3dmodel.model");
        let mut part: Vec<u8> = vec![];
        loop {
            let tail = part.len();
            if f.by_ref().take(1 << 20).read_to_end(&mut part).ok()? == 0 {
                break;
            }
            painted = painted || paint.is_match(&part);
            if main {
                objects += item.find_iter(&part).count() - item.find_iter(&part[..tail]).count();
            }
            part.drain(..part.len().saturating_sub(40));
        }
    }
    let mut has = vec![];
    if painted || colors.len() > 1 {
        has.push("several colors".to_string());
    }
    if objects > 1 {
        has.push(format!("{objects} separate objects"));
    }
    (!has.is_empty()).then(|| {
        format!(
            "The file has {}. This is its plain shape in one piece. To keep them, use `plate` with the source instead.",
            has.join(" and ")
        )
    })
}
