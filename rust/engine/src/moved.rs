//! The calls that have moved to Rust: the Filament screen's, except asking a printer and reading a photo, the print settings',
//! and finding models.

use crate::pass;
use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, HeaderValue, Method, Request, header},
    response::Response,
};
use http_body_util::BodyExt;
use serde_json::{Map, Value};
use std::{env, io::Write, path::PathBuf};
use studio3d_find::{self as find, Answer, Place};
use studio3d_settings as settings;
use studio3d_spools::{Ctx, Fail, read, web};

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
fn place(places: &Places, h: &HeaderMap) -> Option<Place> {
    let out = places.out.as_ref()?;
    Some(match home(h)? {
        Home::Main => Place::new(out, places.downloads.clone()),
        Home::Other(id) => {
            let own = out.join("_people").join(id);
            // the computer's own Downloads belong to its owner, so nobody else gets to see them
            let none = own.join("_downloads");
            Place::new(&own, Some(none))
        }
    })
}

const ADD: &str = "/api/find/add";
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
    let finds = places.out.is_some();
    match *r.method() {
        Method::GET => {
            ["/api/spools", "/api/spools/catalog", "/api/print-settings/saved"].contains(&path)
                || finds && FIND.contains(&path)
        }
        Method::POST if path == ADD => finds && small(find::MAX_BODY),
        Method::POST => {
            let known = ACTIONS.contains(&action(path))
                || WITH_STUDIO.contains(&path) && places.ctx.bambu.is_some()
                || ["/api/print-settings/undo", "/api/print-settings/delete"].contains(&path)
                || finds && FIND_CHANGES.contains(&path);
            known && small(MAX_BODY as u64)
        }
        _ => false,
    }
}

pub async fn answer(places: Places, r: Request<Body>) -> Response {
    let (head, body) = r.into_parts();
    let own = place(&places, &head.headers);
    if head.uri.path() == ADD
        && let Some(own) = own
    {
        return add(own, &head.headers, body).await;
    }
    let Ok(body) = to_bytes(body, MAX_BODY).await else {
        return pass::error(400, "bad request");
    };
    done(move || {
        let (ctx, path) = (&places.ctx, head.uri.path());
        let d: Map<String, Value> = if body.is_empty() {
            Map::new()
        } else {
            serde_json::from_slice(&body).map_err(|_| Fail::Value("bad request".into()))?
        };
        if let Some(own) = own.filter(|_| path.starts_with("/api/find")) {
            let query = url::form_urlencoded::parse(head.uri.query().unwrap_or("").as_bytes())
                .into_owned()
                .collect();
            if let Some(answer) = find::web(ctx, &own, head.method.as_str(), path, &query, &d) {
                return answer;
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
            .map(Answer::Json)
    })
    .await
}

/// A file from the person's phone or computer. It goes to disk as it arrives.
async fn add(own: Place, h: &HeaderMap, mut body: Body) -> Response {
    let name = percent_encoding::percent_decode_str(say(h, "x-file-name"))
        .decode_utf8_lossy()
        .into_owned();
    let (send, mut pieces) = tokio::sync::mpsc::channel::<axum::body::Bytes>(8);
    let writing = done(move || {
        let lost = |e: std::io::Error| Fail::Broken(e.to_string());
        let mut part = find::Part::new(&own.added).map_err(lost)?;
        let mut whole = false;
        while let Some(piece) = pieces.blocking_recv() {
            whole = piece.is_empty(); // the end is an empty piece
            part.write_all(&piece).map_err(lost)?;
        }
        if !whole {
            return Err(Fail::Value("the file did not arrive whole".into()));
        }
        find::add(&own, &name, part).map(Answer::Json)
    });
    let reading = async move {
        while let Some(piece) = body.frame().await {
            let Ok(piece) = piece else { return };
            if let Ok(piece) = piece.into_data()
                && !piece.is_empty()
                && send.send(piece).await.is_err()
            {
                return;
            }
        }
        let _ = send.send(axum::body::Bytes::new()).await;
    };
    tokio::join!(writing, reading).0
}

/// Run something that waits for files or other sites, and say how it went.
async fn done(work: impl FnOnce() -> Result<Answer, Fail> + Send + 'static) -> Response {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(Answer::Json(v))) => pass::json(200, &v),
        Ok(Ok(Answer::Picture(bytes, kind))) => {
            let mut r = Response::new(Body::from(bytes));
            let kind = HeaderValue::from_str(&kind).unwrap_or(HeaderValue::from_static("image/png"));
            r.headers_mut().insert(header::CONTENT_TYPE, kind);
            r.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=86400"),
            );
            r
        }
        Ok(Err(Fail::Value(why) | Fail::NoFile(why) | Fail::Runtime(why))) => pass::error(400, &why),
        Ok(Err(Fail::Missing(what))) => pass::error(400, &format!("missing {what}")),
        Ok(Err(Fail::Broken(why))) => {
            eprintln!("{why}");
            pass::error(500, "Something went wrong.")
        }
        Err(e) => {
            eprintln!("{e}");
            pass::error(500, "Something went wrong.")
        }
    }
}
