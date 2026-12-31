//! Finding a model on another site and bringing it in, with its creator and license. docs/FIND.md says what each site allows.
//!
//! The web server's calls reach this through the Rust engine (`web`, `add`), the rest of the app through Python (`call`).
//! The Python version in harness/studio3d/find is the reference the tests compare against.

pub mod attach;
pub mod inbox;
mod licenses;
mod link;
pub mod sites;
mod thingiverse;
pub mod tidy;

use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};
use studio3d_maker::keys;
use studio3d_spools::{
    Ctx, Fail, Res, keep, must, no,
    py::{Obj, at, or_text, text},
};

pub use inbox::{MAX_BODY, MAX_INSIDE, Part, clean, copy, describe, picture as picture_in};
pub use licenses::explain;

const STEPS: &str = "https://www.thingiverse.com/apps/create";
/// What the files this app can print end with.
const EXTS: [&str; 5] = [".stl", ".3mf", ".obj", ".ply", ".glb"];

/// Where one person's files go. `uploads` is what printing reads, and notes about their origin sit beside it.
#[derive(Clone, Debug)]
pub struct Place {
    pub uploads: PathBuf,
    pub added: PathBuf,
    pub notes: PathBuf,
    pub downloads: Option<PathBuf>,
}

impl Place {
    pub fn new(out: &Path, downloads: Option<PathBuf>) -> Self {
        Self {
            uploads: out.join("_uploads"),
            added: out.join("_find").join("added"),
            notes: out.join("_find").join("sources"),
            downloads,
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        let path = |k: &str| v[k].as_str().map(PathBuf::from);
        Some(Self {
            uploads: path("uploads")?,
            added: path("added")?,
            notes: path("notes")?,
            downloads: path("downloads"),
        })
    }

    /// Keep creator, license and page with the model, so credit is never lost.
    fn remember(&self, upload: &str, source: &Value) -> Res<Value> {
        let kept: Obj = ["site", "title", "creator", "page", "licence"]
            .iter()
            .map(|k| ((*k).into(), source[k].clone()))
            .collect();
        let kept = Value::Object(kept);
        fs::create_dir_all(&self.notes)
            .and_then(|()| {
                keep::write(
                    &self.notes.join(format!("{upload}.json")),
                    kept.to_string(),
                    keep::USUAL,
                )
            })
            .map_err(broken)?;
        Ok(kept)
    }

    /// What is known of where an upload came from.
    pub fn source(&self, upload: &str) -> Value {
        let name = upload.rsplit('/').next().unwrap_or("");
        fs::read(self.notes.join(format!("{name}.json")))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| json!({}))
    }
}

fn broken(e: io::Error) -> Fail {
    Fail::Broken(e.to_string())
}

pub enum Answer {
    Json(Value),
    /// the bytes and what kind they are
    Picture(Vec<u8>, String),
}

fn status(ctx: &Ctx) -> Res {
    Ok(
        json!({"thingiverse": {"connected": keys::get(ctx, "thingiverse")?.is_some(), "get_a_token": STEPS}, "sites": sites::listing("")}),
    )
}

/// Save the token once Thingiverse has accepted it. An empty one disconnects. Only the app's own screen calls this.
fn connect(ctx: &Ctx, token: &Value) -> Res {
    let token = or_text(token);
    let token = token.trim();
    if !token.is_empty() {
        if !token.is_ascii() || token.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return no("that doesn't look like an App Token");
        }
        thingiverse::check(token)?;
    }
    keys::save(ctx, "thingiverse", token)?;
    status(ctx)
}

/// Results from sites with an API, and addresses to open for the rest. A failing site never hides the others.
fn search(ctx: &Ctx, query: &str, page: i64, sort: &str) -> Res {
    let query = query.trim();
    if query.is_empty() {
        return no("type what you're looking for");
    }
    let key = keys::get(ctx, "thingiverse")?;
    let mut out = json!({"query": query, "sites": sites::listing(query), "results": [], "more": false, "total": null, "page": page,
                         "connected": key.is_some(), "problem": null});
    if let Some(key) = key {
        match thingiverse::search(&key, query, page, sort) {
            Ok(found) => {
                for (k, v) in found {
                    out[k] = v;
                }
            }
            Err(Fail::Runtime(why)) => out["problem"] = json!(why),
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// What a pasted link is, and whether the app can fetch it.
fn show(ctx: &Ctx, link: &str) -> Res {
    let mut d = sites::read_link(link)?;
    d["model"] = match (d["site"].as_str(), d["id"].as_str(), keys::get(ctx, "thingiverse")?) {
        (Some("thingiverse"), Some(id), Some(key)) => thingiverse::model(&key, id)?,
        _ => Value::Null,
    };
    Ok(d)
}

fn fetch(ctx: &Ctx, place: &Place, model: &Value, file: &Value) -> Res {
    let key = keys::get(ctx, "thingiverse")?.ok_or_else(|| Fail::Runtime(thingiverse::OFF.into()))?;
    let mut part = Part::new(&place.uploads).map_err(broken)?;
    let (name, source) = thingiverse::fetch(&key, &text(model), &text(file), &mut part)?;
    let upload = part.keep(&name)?;
    let source = place.remember(&upload, &source)?;
    Ok(json!({"upload": upload, "source": source}))
}

/// `page` is the model's page the person downloaded it from. It fills in what the file itself doesn't say.
fn take(place: &Place, from: &str, file: &str, inside: Option<&str>, page: &str) -> Res {
    let path = inbox::locate(place, from, file)?;
    let mut source = inbox::describe(&path, from)
        .map_err(broken)?
        .unwrap_or_else(|| json!({}));
    if !page.is_empty() && source["page"].is_null() {
        let link = sites::read_link(page)?;
        if !link["id"].is_null() {
            source["site"] = link["site"].clone();
            source["page"] = link["page"].clone();
        }
    }
    let upload = inbox::bring_in(&path, inside, &place.uploads)?;
    let source = place.remember(&upload, &source)?;
    Ok(json!({"upload": upload, "source": source}))
}

/// Refuses a file that is no model, by its name.
fn may_add(name: &str) -> Res<()> {
    if inbox::wanted(name) {
        return Ok(());
    }
    no("That isn't a model file. Use an STL, 3MF, OBJ, PLY, GLB or a zip of them.")
}

/// A file sent from this phone or computer, already written to `part` in `place.added`. Zips are fine.
pub fn add(place: &Place, name: &str, part: Part) -> Res {
    may_add(name)?;
    let path = place.added.join(part.keep(name)?);
    match inbox::describe(&path, "added").map_err(broken)? {
        Some(card) => Ok(card),
        None => {
            fs::remove_file(&path).map_err(broken)?;
            no("There is no model in that file.")
        }
    }
}

/// Fetch the file at a web address. {upload, source}, or {choose: card} when a zip holds several models.
fn grab(place: &Place, address: &str) -> Res {
    let path = place.added.join(link::fetch(address, &place.added)?);
    let Some(card) = inbox::describe(&path, "added").map_err(broken)? else {
        fs::remove_file(&path).map_err(broken)?;
        return no("There is no model in that file.");
    };
    if card["inside"].as_array().is_some_and(|a| a.len() > 1) {
        return Ok(json!({"choose": card}));
    }
    let upload = inbox::bring_in(&path, None, &place.uploads)?;
    fs::remove_file(&path).map_err(broken)?;
    let mut source = card;
    source["page"] = address.trim().into();
    let source = place.remember(&upload, &source)?;
    Ok(json!({"upload": upload, "source": source}))
}

/// The same for any address an agent was given: a model's page on a site that allows it, or a file.
fn bring(ctx: &Ctx, place: &Place, address: &str) -> Res {
    let Ok(there) = sites::read_link(address) else {
        return grab(place, address);
    };
    let (true, Some(id)) = (there["site"] == "thingiverse", there["id"].as_str()) else {
        let word = |k: &str| text(&there[k]);
        return no(format!(
            "{} only lets people download, not apps. Give the person {} to open. {} Then they add the file here.",
            word("name"),
            word("page"),
            word("tip")
        ));
    };
    let mut model = thingiverse::model_with(keys::get(ctx, "thingiverse")?, id)?;
    match model["files"].as_array().map(Vec::as_slice) {
        None | Some([]) => no("That model has no file this app can print."),
        Some([one]) => fetch(ctx, place, &id.into(), &one["id"]),
        _ => Ok(json!({"choose": {"model": id, "files": model["files"].take()}})),
    }
}

/// For agents: `search`, `show` and `import`, as `run` in find/api.py. It has no way to save a token.
pub fn run(ctx: &Ctx, place: &Place, action: &str, d: &Value) -> Res {
    let word = |k: &str| or_text(&d[k]);
    match action {
        "search" if sites::looks_like_link(&word("query")) => run(ctx, place, "show", &json!({"link": d["query"]})),
        "search" => {
            let sort = Some(word("sort"))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "relevant".into());
            let mut r = search(ctx, &word("query"), d["page"].as_i64().unwrap_or(1).max(1), &sort)?;
            let ids: Vec<String> = r["results"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| text(&x["id"]))
                .collect();
            if !ids.is_empty() {
                let known = thingiverse::licenses_for(keys::get(ctx, "thingiverse")?.as_deref(), &ids)?;
                for x in r["results"].as_array_mut().into_iter().flatten() {
                    x["licence"] = known[text(&x["id"])].clone();
                }
            }
            Ok(r)
        }
        "show" => match show(ctx, &word("link")) {
            Err(Fail::Value(_)) => Ok(
                json!({"site": null, "page": d["link"], "model": null, "can_import": true,
                "next": "import it as a link; it must be the address of a file"}),
            ),
            r => r.map(|mut r| {
                r["can_import"] = (!r["model"].is_null()).into();
                r
            }),
        },
        "import" if !word("link").is_empty() => bring(ctx, place, &word("link")),
        "import" => fetch(ctx, place, &d["model"], &d["file"]),
        _ => no("choose search, show or import"),
    }
}

/// What the Find screen asks, apart from `add`. None: not one of ours.
pub fn web(
    ctx: &Ctx,
    place: &Place,
    method: &str,
    path: &str,
    query: &HashMap<String, String>,
    d: &Obj,
) -> Option<Res<Answer>> {
    let q = |k: &str| query.get(k).map_or("", String::as_str);
    let answer = match (method, path.strip_prefix("/api/find")?) {
        ("GET", "") => status(ctx),
        ("GET", "/search") => search_or_link(ctx, q("q"), q("page"), q("sort")),
        ("GET", "/licences") => keys::get(ctx, "thingiverse").and_then(|k| {
            let ids: Vec<_> = q("ids")
                .split(',')
                .filter(|i| !i.is_empty())
                .map(String::from)
                .collect();
            Ok(json!({"licences": thingiverse::licenses_for(k.as_deref(), &ids)?}))
        }),
        ("GET", "/model") => keys::get(ctx, "thingiverse").and_then(|k| thingiverse::model_with(k, q("id"))),
        ("GET", "/downloads") => Ok(inbox::recent(place.downloads.as_deref(), inbox::DAYS, inbox::SHOWN)),
        ("GET", "/source") => Ok(json!({"source": place.source(q("upload"))})),
        ("GET", "/picture") => return Some(picture(place, q("u"), q("where"), q("file"))),
        ("POST", "/use") => take(
            place,
            &or_text(at(d, "where")),
            &or_text(at(d, "file")),
            at(d, "inside").as_str().filter(|s| !s.is_empty()),
            &or_text(at(d, "page")),
        ),
        ("POST", "/fetch") => must(d, "model").and_then(|m| fetch(ctx, place, m, must(d, "file")?)),
        ("POST", "/connect") => connect(ctx, at(d, "token")),
        _ => return None,
    };
    Some(answer.map(Answer::Json).map_err(|e| match e {
        Fail::Missing(what) => Fail::Value(format!("missing '{what}'")),
        e => e,
    }))
}

fn search_or_link(ctx: &Ctx, q: &str, page: &str, sort: &str) -> Res {
    if sites::looks_like_link(q) {
        return Ok(json!({"link": show(ctx, q)?}));
    }
    let page = match page.trim() {
        "" => 1,
        p => p.parse().map_err(|_| Fail::Value("that page isn't a number".into()))?,
    };
    search(ctx, q, page, if sort.is_empty() { "relevant" } else { sort })
}

/// Pictures come through here, so the other site never sees who is looking.
fn picture(place: &Place, address: &str, from: &str, file: &str) -> Res<Answer> {
    let (body, kind) = if address.is_empty() {
        (inbox::picture(&inbox::locate(place, from, file)?)?, "image/png".into())
    } else {
        thingiverse::picture(address)?
    };
    Ok(Answer::Picture(body, kind))
}

/// The Python functions by name, with their arguments by name. None: not one of ours.
pub fn call(ctx: &Ctx, name: &str, a: &Map<String, Value>) -> Option<Res> {
    let v = |k: &str| at(a, k);
    let word = |k: &str| or_text(v(k));
    let place = || Place::from_json(v("place")).ok_or_else(|| Fail::Broken("no place was given".into()));
    let inside = v("inside").as_str().filter(|s| !s.is_empty());
    Some(match name {
        "api.status" => status(ctx),
        "api.connect" => connect(ctx, v("token")),
        "api.search" => search(ctx, &word("query"), v("page").as_i64().unwrap_or(1), &word("sort")),
        "api.show" => show(ctx, &word("link")),
        "api.fetch" => place().and_then(|p| fetch(ctx, &p, v("model"), v("file"))),
        "api.use" => place().and_then(|p| take(&p, &word("where"), &word("file"), inside, &word("page"))),
        "thingiverse.licences_for" => keys::get(ctx, "thingiverse").and_then(|k| {
            let ids: Vec<_> = v("ids").as_array().into_iter().flatten().map(text).collect();
            thingiverse::licenses_for(k.as_deref(), &ids)
        }),
        "thingiverse.model" => keys::get(ctx, "thingiverse").and_then(|k| thingiverse::model_with(k, &text(v("tid")))),
        "thingiverse.connected" => keys::get(ctx, "thingiverse").map(|k| json!(k.is_some())),
        "inbox.recent" => Ok(inbox::recent(
            v("downloads").as_str().map(Path::new),
            v("days").as_f64().unwrap_or(inbox::DAYS),
            v("limit").as_u64().map_or(inbox::SHOWN, |n| n as usize),
        )),
        "inbox.describe" => inbox::describe(Path::new(&word("path")), &word("where"))
            .map(|d| d.unwrap_or(Value::Null))
            .map_err(broken),
        "inbox.bring_in" => {
            inbox::bring_in(Path::new(&word("path")), inside, Path::new(&word("uploads"))).map(Value::from)
        }
        "api.grab" => place().and_then(|p| grab(&p, &word("address"))),
        "link._check" => link::check(&word("url")).map(Value::from),
        "link._public" => Ok(json!(word("ip").parse().is_ok_and(link::public))),
        "link._name" => Ok(json!(link::name(&word("url"), v("said").as_str()))),
        "tidy._waiting" => Ok(json!(tidy::waiting(
            Path::new(&word("out")),
            v("than").as_f64().unwrap_or(f64::MAX)
        ))),
        "tidy._unused" => tidy::unused(
            Path::new(&word("out")),
            &ctx.config,
            v("than").as_f64().unwrap_or(f64::MAX),
        )
        .map(|p| json!(p)),
        "incoming._point" => attach::point(Path::new(&word("root")), v("d")),
        "incoming._take" => attach::take(Path::new(&word("root")), &word("name"), Path::new(&word("path"))),
        "incoming.have" => attach::have(Path::new(&word("root")), &word("upload")),
        "incoming.read" => attach::read(Path::new(&word("root")), &word("aid")).map(|d| json!(d)),
        "incoming.path" => attach::path(Path::new(&word("root")), v("d"), inside).map(|p| json!(p)),
        "incoming.said" => attach::said(Path::new(&word("root")), &word("aid")).map(Value::from),
        "incoming.credit" => Ok(attach::credit(Path::new(&word("out")), &word("upload"))),
        "incoming.about_3mf" => Ok(json!(attach::about_3mf(Path::new(&word("path"))))),
        "licences.explain" => Ok(licenses::explain(&word("text"))),
        "sites.read_link" => sites::read_link(&word("url")),
        "sites.looks_like_link" => Ok(json!(sites::looks_like_link(&word("text")))),
        "sites.listing" => Ok(json!(sites::listing(&word("query")))),
        _ => return None,
    })
}
