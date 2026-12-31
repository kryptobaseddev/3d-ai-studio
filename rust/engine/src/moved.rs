//! The calls that have moved to Rust: the Filament screen's, except asking a printer and reading a photo, the print settings',
//! finding models, and My Prints except what makes, prints or deletes one.

use crate::pass;
use axum::{
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, HeaderValue, Method, Request, header},
    response::Response,
};
use http_body_util::BodyExt;
use serde_json::{Map, Value, json};
use std::{
    env,
    io::Write,
    path::{Path, PathBuf},
};
use studio3d_find::{self as find, Place};
use studio3d_prints::{self as prints, Desk};
use studio3d_settings as settings;
use studio3d_spools::{Ctx, Fail, read, web};
use tokio::io::AsyncReadExt;
use tokio_util::io::ReaderStream;

const MAX_BODY: usize = 1 << 20;
const ACTIONS: [&str; 17] = [
    "list",
    "get",
    "find",
    "place-names",
    "add",
    "adopt",
    "update",
    "place",
    "take-out",
    "weigh",
    "use",
    "dried",
    "archive",
    "restore",
    "tag",
    "print-used",
    "address",
];

/// These read Bambu Studio's profiles, so without them Python looks again and explains.
const WITH_STUDIO: [&str; 3] = [
    "/api/print-settings",
    "/api/print-settings/check",
    "/api/print-settings/save",
];

#[derive(Clone)]
pub struct Places {
    ctx: Ctx,
    /// the first account's folder, and the downloads folder when one was named
    out: Option<PathBuf>,
    downloads: Option<PathBuf>,
}

/// Where Python keeps things. None leaves these calls to Python.
pub fn places() -> Option<Places> {
    let v: Value = serde_json::from_str(&env::var("ENGINE_PLACES").ok()?).ok()?;
    let path = |k: &str| v[k].as_str().map(PathBuf::from);
    Some(Places {
        ctx: Ctx::from_json(&v)?,
        out: path("out"),
        downloads: path("downloads"),
    })
}

fn say<'a>(h: &'a HeaderMap, k: &str) -> &'a str {
    h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("")
}

/// Whose things a call may see, as app/people.py has it. The web server names the folder in X-Home.
enum Home<'a> {
    Main,
    Other(&'a str),
}

fn home(h: &HeaderMap) -> Option<Home<'_>> {
    match say(h, "x-home") {
        "main" => Some(Home::Main),
        id if (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric()) => Some(Home::Other(id)),
        _ => None,
    }
}

/// This person's own folders.
fn own(places: &Places, h: &HeaderMap) -> Option<(Place, Desk)> {
    let out = places.out.as_ref()?;
    let desk = |out: PathBuf, main| Desk {
        out,
        data: places.ctx.data.clone(),
        main,
    };
    Some(match home(h)? {
        Home::Main => (Place::new(out, places.downloads.clone()), desk(out.clone(), true)),
        Home::Other(id) => {
            let own = out.join("_people").join(id);
            // the computer's own Downloads belong to its owner, so nobody else gets to see them
            let none = own.join("_downloads");
            (Place::new(&own, Some(none)), desk(own, false))
        }
    })
}

/// These take a file, which goes to disk as it arrives.
const ADD: &str = "/api/find/add";
const UPLOAD: &str = "/api/upload";
const PRINTS: [&str; 4] = ["/api/jobs", "/api/designs", "/api/designs/picture", UPLOAD];
const PRINT_CHANGES: [&str; 2] = ["/api/jobs/hide", "/api/job/edit"];
const FIND: [&str; 7] = [
    "/api/find",
    "/api/find/search",
    "/api/find/licences",
    "/api/find/model",
    "/api/find/downloads",
    "/api/find/picture",
    "/api/find/source",
];
const FIND_CHANGES: [&str; 3] = ["/api/find/use", "/api/find/fetch", "/api/find/connect"];

fn action(path: &str) -> &str {
    path.strip_prefix("/api/spools/").unwrap_or("")
}

/// A call a signed-in person makes that we can answer. Anything unusual goes to Python, which says what is wrong with it.
pub fn ours(places: &Places, r: &Request<Body>) -> bool {
    let h = r.headers();
    if say(h, "x-person").is_empty() || say(h, "x-private") == "1" || home(h).is_none() {
        return false;
    }
    let path = r.uri().path();
    let small = |most: u64| {
        say(h, header::CONTENT_LENGTH.as_str())
            .parse::<u64>()
            .is_ok_and(|n| n <= most)
    };
    let own = places.out.is_some();
    match *r.method() {
        Method::GET => {
            ["/api/spools", "/api/spools/catalog", "/api/print-settings/saved"].contains(&path)
                || own
                    && (FIND.contains(&path)
                        || PRINTS.contains(&path)
                        || path.starts_with("/files/") && !path.contains('%'))
        }
        Method::POST if path == ADD || path == UPLOAD => own && small(find::MAX_BODY),
        Method::POST => {
            let known = ACTIONS.contains(&action(path))
                || WITH_STUDIO.contains(&path) && places.ctx.bambu.is_some()
                || ["/api/print-settings/undo", "/api/print-settings/delete"].contains(&path)
                || own && (FIND_CHANGES.contains(&path) || PRINT_CHANGES.contains(&path));
            known && small(MAX_BODY as u64)
        }
        _ => false,
    }
}

/// What to send back.
enum Reply {
    Json(Value),
    Bytes(Vec<u8>, String),
    File(PathBuf, &'static str, Option<String>),
    NotFound,
    /// it needs something that is still Python
    Python,
}

impl From<find::Answer> for Reply {
    fn from(a: find::Answer) -> Self {
        match a {
            find::Answer::Json(v) => Self::Json(v),
            find::Answer::Picture(bytes, kind) => Self::Bytes(bytes, kind),
        }
    }
}

impl From<prints::Answer> for Reply {
    fn from(a: prints::Answer) -> Self {
        match a {
            prints::Answer::Json(v) => Self::Json(v),
            prints::Answer::File(path, kind, name) => Self::File(path, kind, name),
            prints::Answer::NotFound => Self::NotFound,
            prints::Answer::Python => Self::Python,
        }
    }
}

pub async fn answer(places: Places, python: &pass::Python, r: Request<Body>) -> Response {
    let (head, body) = r.into_parts();
    let own = own(&places, &head.headers);
    if let ADD | UPLOAD = head.uri.path()
        && head.method == Method::POST
        && let Some((place, _)) = own
    {
        return add(place, head.uri.path() == ADD, &head.headers, body).await;
    }
    let Ok(body) = to_bytes(body, MAX_BODY).await else {
        return pass::error(400, "bad request");
    };
    let again = Request::from_parts(head.clone(), Body::from(body.clone()));
    let reply = run(move || {
        let (ctx, path) = (&places.ctx, head.uri.path());
        let d: Map<String, Value> = if body.is_empty() {
            Map::new()
        } else {
            serde_json::from_slice(&body).map_err(|_| Fail::Value("bad request".into()))?
        };
        if let Some((place, desk)) = own {
            let query = url::form_urlencoded::parse(head.uri.query().unwrap_or("").as_bytes())
                .into_owned()
                .collect();
            let method = head.method.as_str();
            if let Some(answer) = find::web(ctx, &place, method, path, &query, &d) {
                return answer.map(Reply::from);
            }
            if let Some(answer) = prints::web(&desk, method, path, &query, &d) {
                return answer.map(Reply::from);
            }
        }
        let answer = if head.method == Method::GET {
            read(ctx, path)
        } else {
            None
        };
        answer
            .or_else(|| settings::web(ctx, path, &d))
            .or_else(|| web(ctx, action(path), &d))
            .unwrap_or_else(|| Err(Fail::Value("not found".into())))
            .map(Reply::Json)
    })
    .await;
    match reply {
        Ok(Reply::Python) => python.ask(again).await,
        reply => send(reply).await,
    }
}

/// A file from the person's phone or computer. It goes to disk as it arrives. `sort` looks at what it is, zips included; without
/// it the file becomes the model with that name.
async fn add(own: Place, sort: bool, h: &HeaderMap, mut body: Body) -> Response {
    let name = percent_encoding::percent_decode_str(say(h, "x-file-name"))
        .decode_utf8_lossy()
        .into_owned();
    let (pieces_in, mut pieces) = tokio::sync::mpsc::channel::<Bytes>(8);
    let writing = run(move || {
        let lost = |e: std::io::Error| Fail::Broken(e.to_string());
        let mut part = find::Part::new(if sort { &own.added } else { &own.uploads }).map_err(lost)?;
        let mut whole = false;
        while let Some(piece) = pieces.blocking_recv() {
            whole = piece.is_empty(); // the end is an empty piece
            part.write_all(&piece).map_err(lost)?;
        }
        if !whole {
            return Err(Fail::Value("the file did not arrive whole".into()));
        }
        if sort {
            return find::add(&own, &name, part).map(Reply::Json);
        }
        let name = prints::upload_name(&name)?;
        part.replace(name).map_err(lost)?;
        Ok(Reply::Json(json!({"upload": name})))
    });
    let reading = async move {
        while let Some(piece) = body.frame().await {
            let Ok(piece) = piece else { return };
            if let Ok(piece) = piece.into_data()
                && !piece.is_empty()
                && pieces_in.send(piece).await.is_err()
            {
                return;
            }
        }
        let _ = pieces_in.send(Bytes::new()).await;
    };
    send(tokio::join!(writing, reading).0).await
}

/// Run something that waits for files or other sites.
async fn run(work: impl FnOnce() -> Result<Reply, Fail> + Send + 'static) -> Result<Reply, Fail> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(Fail::Broken(e.to_string())))
}

async fn send(reply: Result<Reply, Fail>) -> Response {
    match reply {
        Ok(Reply::Json(v)) => pass::json(200, &v),
        Ok(Reply::Bytes(bytes, kind)) => {
            let mut r = Response::new(Body::from(bytes));
            let kind = HeaderValue::from_str(&kind).unwrap_or(HeaderValue::from_static("image/png"));
            r.headers_mut().insert(header::CONTENT_TYPE, kind);
            r.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=86400"),
            );
            r
        }
        Ok(Reply::File(path, kind, name)) => file(&path, kind, name).await.unwrap_or_else(|e| {
            eprintln!("{}: {e}", path.display());
            pass::error(500, "Something went wrong.")
        }),
        Ok(Reply::NotFound | Reply::Python) => pass::error(404, "not found"),
        Err(Fail::Value(why) | Fail::NoFile(why) | Fail::Runtime(why) | Fail::Printer(why)) => pass::error(400, &why),
        Err(Fail::Denied(why)) => pass::error(403, &why),
        Err(Fail::Missing(what)) => pass::error(400, &format!("missing {what}")),
        Err(Fail::Broken(why)) => {
            eprintln!("{why}");
            pass::error(500, "Something went wrong.")
        }
    }
}

/// A file, read as it is sent.
async fn file(path: &Path, kind: &'static str, name: Option<String>) -> std::io::Result<Response> {
    let f = tokio::fs::File::open(path).await?;
    let size = f.metadata().await?.len();
    let mut r = Response::new(Body::from_stream(ReaderStream::with_capacity(f.take(size), 1 << 16)));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(name) = name {
        // made of a print's folder name and one of ours, so there is nothing to escape
        let v = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(std::io::Error::other)?;
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(r)
}
