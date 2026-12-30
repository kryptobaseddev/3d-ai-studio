//! The calls that have moved to Rust: the Filament screen's, except asking a printer and reading a photo, and the print settings'.

use crate::pass;
use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, header},
    response::Response,
};
use serde_json::{Map, Value};
use std::env;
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

/// Where Python keeps things. None leaves these calls to Python.
pub fn places() -> Option<Ctx> {
    Ctx::from_json(&serde_json::from_str(&env::var("ENGINE_PLACES").ok()?).ok()?)
}

fn action(path: &str) -> &str {
    path.strip_prefix("/api/spools/").unwrap_or("")
}

/// A call a signed-in person makes that we can answer. Anything unusual goes to Python, which says what is wrong with it.
pub fn ours(ctx: &Ctx, r: &Request<Body>) -> bool {
    let head = |k| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
    if head("x-person").is_empty() || head("x-private") == "1" {
        return false;
    }
    let path = r.uri().path();
    match *r.method() {
        Method::GET => ["/api/spools", "/api/spools/catalog", "/api/print-settings/saved"].contains(&path),
        Method::POST => {
            let size = head(header::CONTENT_LENGTH.as_str()).parse::<usize>();
            let known = ACTIONS.contains(&action(path))
                || WITH_STUDIO.contains(&path) && ctx.bambu.is_some()
                || ["/api/print-settings/undo", "/api/print-settings/delete"].contains(&path);
            known && size.is_ok_and(|n| n <= MAX_BODY)
        }
        _ => false,
    }
}

pub async fn answer(ctx: Ctx, r: Request<Body>) -> Response {
    let (head, body) = r.into_parts();
    let Ok(body) = to_bytes(body, MAX_BODY).await else {
        return pass::error(400, "bad request");
    };
    let done = tokio::task::spawn_blocking(move || {
        let path = head.uri.path();
        if head.method == Method::GET {
            return read(&ctx, path).or_else(|| settings::web(&ctx, path, &Map::new()));
        }
        let d: Map<String, Value> = if body.is_empty() {
            Map::new()
        } else {
            match serde_json::from_slice(&body) {
                Ok(d) => d,
                Err(_) => return Some(Err(Fail::Value("bad request".into()))),
            }
        };
        settings::web(&ctx, path, &d).or_else(|| web(&ctx, action(path), &d))
    });
    match done.await {
        Ok(Some(Ok(v))) => pass::json(200, &v),
        Ok(Some(Err(Fail::Value(why) | Fail::NoFile(why) | Fail::Runtime(why)))) => pass::error(400, &why),
        Ok(Some(Err(Fail::Missing(what)))) => pass::error(400, &format!("missing {what}")),
        Ok(None) => pass::error(400, "not found"),
        Ok(Some(Err(Fail::Broken(why)))) => {
            eprintln!("{why}");
            pass::error(500, "Something went wrong.")
        }
        Err(e) => {
            eprintln!("{e}");
            pass::error(500, "Something went wrong.")
        }
    }
}
