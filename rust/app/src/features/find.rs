//! Searches the model sites and brings a model in, with its creator and license.

use super::files;
use crate::{
    App, Desk, Heads, Reply, Request, Said,
    agents::{Call, Out},
    some,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};
use studio3d_find::{Answer, tidy};
use studio3d_spools::{
    Res, no,
    py::{Obj, or_text},
};

const DAY: f64 = 86400.0;

/// A file someone sent, kept until they pick what is in it.
pub fn added(desk: &Desk, name: &str, body: &[u8]) -> Res {
    let place = desk.place();
    fs::create_dir_all(&place.added)?;
    studio3d_find::add(&place, name, files::part(&place.added, body)?)
}

fn places(desk: &Desk) -> Value {
    let p = desk.place();
    json!({"uploads": p.uploads, "added": p.added, "notes": p.notes, "downloads": p.downloads})
}

// ---- files nothing needs

fn days() -> f64 {
    let said = env::var("STUDIO3D_KEEP_DAYS").unwrap_or_default();
    let said = if said.is_empty() {
        Some(30.0)
    } else {
        said.trim().parse::<f64>().ok()
    };
    said.map_or(30.0, |d| d.max(0.0))
}

/// Those Clear would remove. Nothing from the last day ever counts.
fn found(desk: &Desk) -> Res<Vec<PathBuf>> {
    let mut all = tidy::waiting(&desk.out, DAY);
    all.extend(tidy::unused(&desk.out, &desk.ctx().config, DAY)?);
    Ok(all)
}

fn temp(desk: &Desk) -> Res {
    let sizes: Vec<u64> = found(desk)?
        .iter()
        .filter_map(|p| Some(fs::metadata(p).ok()?.len()))
        .collect();
    Ok(json!({"files": sizes.len(), "bytes": sizes.iter().sum::<u64>(), "days": days()}))
}

fn remove(all: &[PathBuf]) -> (usize, u64) {
    let one = |p: &PathBuf| {
        let size = fs::metadata(p).ok()?.len();
        fs::remove_file(p).ok().map(|()| size)
    };
    let gone: Vec<u64> = all.iter().filter_map(one).collect();
    (gone.len(), gone.iter().sum())
}

fn clear(desk: &Desk) -> Res {
    let (n, size) = {
        let _turn = desk.turn(); // a print being made ready may be reading one
        remove(&found(desk)?)
    };
    let mut out = json!({"cleared": n, "freed": size});
    for (k, v) in temp(desk)?.as_object().into_iter().flatten() {
        out[k] = v.clone();
    }
    Ok(out)
}

/// The part that happens by itself, for everyone's folders.
fn sweep(out: &Path) {
    let days = days();
    if days == 0.0 {
        return;
    }
    let people = fs::read_dir(out.join("_people")).into_iter().flatten().flatten();
    for home in std::iter::once(out.to_path_buf()).chain(people.map(|e| e.path())) {
        remove(&tidy::waiting(&home, DAY.max(days * DAY)));
    }
}

pub fn start(app: &Arc<App>) {
    let out = app.out.clone();
    thread::spawn(move || {
        loop {
            sweep(&out);
            thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

// ---- the two ways in

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    if private || !r.path.starts_with("/api/find") {
        return None;
    }
    let desk = &r.desk;
    let json = match asked {
        "POST /api/find/add" => {
            let name = crate::percent(r.head("x-file-name"));
            added(desk, &name, &r.body)
        }
        "POST /api/find/link" => r.json().and_then(|d| {
            desk.ask(
                "api.grab",
                json!({"place": places(desk), "address": or_text(&d["link"])}),
            )
        }),
        "GET /api/find/temp" => temp(desk),
        "POST /api/find/temp/clear" => clear(desk),
        _ => {
            let d = match r.json() {
                Ok(d) => d,
                Err(e) => return Some(Err(e)),
            };
            let none = Obj::new();
            let method = if r.method == "HEAD" { "GET" } else { &r.method };
            let d = d.as_object().unwrap_or(&none);
            return Some(
                studio3d_find::web(desk.ctx(), &desk.place(), method, &r.path, &r.query, d)?.map(|a| match a {
                    Answer::Json(v) => v.into(),
                    Answer::Picture(body, kind) => Reply::Bytes(body, Heads::of(kind).cache(crate::A_DAY)),
                }),
            );
        }
    };
    Some(json.map(Into::into))
}

fn import(c: &Call, a: &Value) -> Res {
    let desk = &c.desk;
    let r = if some(a, "link").is_some() {
        let r = studio3d_find::run(desk.ctx(), &desk.place(), "import", a)?;
        let m = &r["choose"];
        if m["model"].is_string() {
            return Ok(json!({"choose": m["files"], "model": m["model"]}));
        }
        if m.is_object() {
            return Ok(json!({"choose": m["inside"], "zip": m["file"]}));
        }
        r
    } else if some(a, "model").is_some() && some(a, "file").is_some() {
        studio3d_find::run(desk.ctx(), &desk.place(), "import", a)?
    } else if let Some((from, file)) = some(a, "download")
        .map(|f| ("downloads", f))
        .or_else(|| some(a, "zip").map(|f| ("added", f)))
    {
        desk.ask(
            "api.use",
            json!({"place": places(desk), "where": from, "file": file, "inside": a["inside"], "page": ""}),
        )?
    } else {
        return no("give link, or model and file, or download, or zip");
    };
    Ok(json!({"file": r["upload"], "source": r["source"]}))
}

fn search(c: &Call, a: &Value) -> Res {
    let (desk, place) = (&c.desk, c.desk.place());
    let mut r = studio3d_find::run(desk.ctx(), &place, "search", a)?;
    if r["results"].is_array() {
        r["downloads"] = desk.ask("inbox.recent", json!({"downloads": place.downloads}))?;
    }
    Ok(r)
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let a = Value::from(a.clone());
    let done = match name {
        "find_models" => search(c, &a),
        "find_import" => import(c, &a),
        "find_temporary" => temp(&c.desk),
        "find_clear" => clear(&c.desk),
        _ => return None,
    };
    Some(done.map(Out::Data))
}
