//! Thingiverse's official API (thingiverse.com/developers). Read only, with the person's own app token.
//!
//! Its limit is 300 requests every 5 minutes. Search results carry no license, so that takes one request per model; pages
//! are small and answers are remembered for a while.

use crate::{EXTS, licenses, sites::quote};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    env,
    io::{Read, Write},
    sync::{Arc, LazyLock, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, at, text, truthy},
};
use ureq::{
    Agent,
    http::header,
    tls::{RootCerts, TlsConfig},
};
use url::Url;

const PER_PAGE: usize = 12;
const MAX_FILE: u64 = 200 << 20;
const MAX_PICTURE: u64 = 6 << 20;
const MAX_ANSWER: u64 = 20 << 20;
const MAX_HOPS: usize = 10;
const SORTS: [&str; 4] = ["relevant", "popular", "newest", "makes"];
const REMEMBER: Duration = Duration::from_secs(3600);
pub const OFF: &str = "Thingiverse isn't connected yet. Add your free app token in Settings.";
const AWAY: &str = "Can't reach Thingiverse. Check the internet connection.";
const UNREADABLE: &str = "Thingiverse sent something unreadable. Try again in a minute.";

type Seen = HashMap<String, (Instant, Arc<Obj>)>;
static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Mutex::default);

static WEB: LazyLock<Agent> = LazyLock::new(|| {
    let slow = Some(Duration::from_secs(30));
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    Agent::config_builder()
        .tls_config(tls)
        .user_agent("studio3d")
        .http_status_as_error(false)
        .max_redirects(0) // `ask` follows them, after checking where they go
        .max_redirects_will_error(false)
        .timeout_resolve(slow)
        .timeout_connect(slow)
        .timeout_recv_response(slow)
        .timeout_per_read(slow)
        .build()
        .into()
});

fn away<E>(_: E) -> Fail {
    Fail::Runtime(AWAY.into())
}

fn sorry<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Runtime(why.into()))
}

fn base() -> String {
    env::var("STUDIO3D_THINGIVERSE_URL")
        .unwrap_or_else(|_| "https://api.thingiverse.com".into())
        .trim_end_matches('/')
        .into()
}

/// Files and pictures come only from Thingiverse itself (or the stand-in used by tests).
fn allowed(u: &Url) -> bool {
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    if Url::parse(&base()).is_ok_and(|b| b.origin() == u.origin()) {
        return true;
    }
    let host = u.host_str().unwrap_or("");
    u.scheme() == "https" && u.port().is_none() && (host == "thingiverse.com" || host.ends_with(".thingiverse.com"))
}

/// The address, when it is Thingiverse's.
fn ours(v: &Value) -> Option<&str> {
    let s = v.as_str()?;
    allowed(&Url::parse(s).ok()?).then_some(s)
}

/// Where a redirect leads, and the token if it may go along.
fn follow<'t>(from: &Url, to: &str, token: Option<&'t str>) -> Res<(Url, Option<&'t str>)> {
    let to = from.join(to).map_err(away)?;
    if !allowed(&to) {
        return sorry("Thingiverse sent us to another website, so the download was stopped.");
    }
    let token = token.filter(|_| to.origin() == from.origin());
    Ok((to, token))
}

/// Read an address into `to`, and say what kind of thing it was. Redirects stay inside Thingiverse and never carry the token
/// to another host.
fn ask(url: &str, mut token: Option<&str>, limit: u64, to: &mut dyn Write) -> Res<String> {
    let mut at = Url::parse(url).map_err(away)?;
    for _ in 0..=MAX_HOPS {
        let mut r = WEB.get(at.as_str());
        if let Some(t) = token {
            r = r.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let mut r = r.call().map_err(away)?;
        let head = |k: header::HeaderName| r.headers().get(k).and_then(|v| v.to_str().ok());
        let code = r.status().as_u16();
        if let (301 | 302 | 303 | 307 | 308, Some(next)) = (code, head(header::LOCATION)) {
            (at, token) = follow(&at, next, token)?;
            continue;
        }
        if !(200..300).contains(&code) {
            // a robot check. It is theirs to make; never worked around
            if r.headers().get("cf-mitigated").is_some_and(|v| !v.is_empty()) {
                return sorry(
                    "Thingiverse wants to check that a person is asking, which an app can't answer. \
                     Open Thingiverse in your browser instead, or try again later.",
                );
            }
            return sorry(match code {
                401 => "Thingiverse didn't accept the app token. Add it again in Settings.".into(),
                403 => "Thingiverse doesn't share that one with other apps.".into(),
                404 => "Thingiverse doesn't have that model any more.".into(),
                429 => "That's a lot of searching. Thingiverse asks us to wait up to 5 minutes.".into(),
                _ => format!("Thingiverse had a problem ({code}). Try again in a minute."),
            });
        }
        let kind = head(header::CONTENT_TYPE)
            .and_then(|k| k.split(';').next())
            .map(|k| k.trim().to_lowercase())
            .filter(|k| k.matches('/').count() == 1)
            .unwrap_or_else(|| "text/plain".into());
        copy(&mut r.body_mut().as_reader(), limit, to)?;
        return Ok(kind);
    }
    sorry(AWAY)
}

fn copy(from: &mut dyn Read, limit: u64, to: &mut dyn Write) -> Res<()> {
    let (mut chunk, mut size) = (vec![0; 1 << 16], 0);
    loop {
        let n = from.read(&mut chunk).map_err(away)?;
        if n == 0 {
            return Ok(());
        }
        size += n as u64;
        if size > limit {
            return no("that file is too big");
        }
        to.write_all(&chunk[..n]).map_err(|e| Fail::Broken(e.to_string()))?;
    }
}

fn get(token: &str, path: &str) -> Res {
    let mut body = Vec::new();
    ask(&(base() + path), Some(token), MAX_ANSWER, &mut body)?;
    serde_json::from_slice(&body).map_err(|_| Fail::Runtime(UNREADABLE.into()))
}

/// Fails unless Thingiverse accepts the token.
pub fn check(token: &str) -> Res<()> {
    match get(token, "/search/hook?per_page=1&type=things") {
        Err(Fail::Runtime(why)) if why.contains("app token") => {
            no("Thingiverse didn't accept that token. Copy the one called App Token.")
        }
        r => r.map(|_| ()),
    }
}

fn number(v: &str) -> Res<&str> {
    if (1..=12).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(v);
    }
    no("that isn't a Thingiverse model number")
}

fn card(t: &Obj) -> Value {
    let none = Obj::new();
    let within = |k: &str| at(t, k).as_object().unwrap_or(&none);
    let creator = within("creator");
    let id = text(at(t, "id"));
    let picture = [
        at(t, "preview_image"),
        at(t, "thumbnail"),
        at(within("default_image"), "url"),
    ]
    .into_iter()
    .find_map(ours);
    let title = at(t, "name");
    json!({
        "site": "thingiverse", "id": id, "title": if truthy(title) { title.clone() } else { json!("Untitled") },
        "creator": at(creator, "name"), "creator_page": ours(at(creator, "public_url")),
        "page": ours(at(t, "public_url")).map_or_else(|| format!("https://www.thingiverse.com/thing:{id}"), String::from),
        "picture": picture, "likes": at(t, "like_count"), "makes": t.get("make_count").unwrap_or_else(|| at(t, "makecount")),
        "licence": license(t),
    })
}

fn license(t: &Obj) -> Value {
    licenses::explain(at(t, "license").as_str().unwrap_or(""))
}

/// {results, total, page, more}
pub fn search(token: &str, query: &str, page: i64, sort: &str) -> Res<Vec<(&'static str, Value)>> {
    let page = page.clamp(1, 500);
    if !SORTS.contains(&sort) {
        return no(format!("sort by one of {}", SORTS.join(", ")));
    }
    let q: String = query.chars().take(200).collect();
    let d = get(
        token,
        &format!(
            "/search/{}?type=things&per_page={PER_PAGE}&page={page}&sort={sort}",
            quote(&q, "_.-~")
        ),
    )?;
    let hits = if d.is_object() { d.get("hits") } else { Some(&d) };
    let Some(hits) = hits.map_or(Some(&[][..]), |h| h.as_array().map(Vec::as_slice)) else {
        return sorry(UNREADABLE);
    };
    let total = d.get("total").cloned().unwrap_or(Value::Null);
    let more = match total.as_i64() {
        Some(n) => page * (PER_PAGE as i64) < n,
        None => hits.len() == PER_PAGE,
    };
    let results: Vec<_> = hits
        .iter()
        .filter_map(Value::as_object)
        .filter(|t| truthy(at(t, "id")) && !truthy(at(t, "is_nsfw")))
        .map(card)
        .collect();
    Ok(vec![
        ("results", json!(results)),
        ("total", total),
        ("page", json!(page)),
        ("more", json!(more)),
    ])
}

fn thing(token: &str, id: &str) -> Res<Arc<Obj>> {
    let key = format!("{}/things/{id}", base());
    let seen = || SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((when, t)) = seen().get(&key)
        && when.elapsed() < REMEMBER
    {
        return Ok(t.clone());
    }
    let Value::Object(t) = get(token, &format!("/things/{id}"))? else {
        return sorry(UNREADABLE);
    };
    if !truthy(at(&t, "id")) {
        return sorry(UNREADABLE);
    }
    let t = Arc::new(t);
    let mut all = seen();
    if all.len() > 500 {
        all.clear();
    }
    all.insert(key, (Instant::now(), t.clone()));
    Ok(t)
}

/// {id: license or None}. One that can't be read is None, and the screen says to check the page.
pub fn licenses_for(token: Option<&str>, ids: &[String]) -> Res {
    let ids = ids.iter().map(|i| number(i)).collect::<Res<Vec<_>>>()?;
    let ids = &ids[..ids.len().min(PER_PAGE)];
    let one = |id: &str| {
        token
            .and_then(|t| thing(t, id).ok())
            .map_or(Value::Null, |t| license(&t))
    };
    let mut out = Map::new();
    for some in ids.chunks(4) {
        let found: Vec<_> = thread::scope(|s| {
            let asked: Vec<_> = some.iter().map(|id| s.spawn(|| one(id))).collect();
            asked.into_iter().map(|a| a.join().unwrap_or(Value::Null)).collect()
        });
        out.extend(some.iter().map(|id| id.to_string()).zip(found));
    }
    Ok(Value::Object(out))
}

fn printable(f: &Value) -> bool {
    let name = f["name"].as_str().unwrap_or("").to_lowercase();
    EXTS.iter().any(|e| name.ends_with(e))
}

/// `model`, for when there may be no token yet.
pub fn model_with(token: Option<String>, id: &str) -> Res {
    number(id)?;
    model(&token.ok_or_else(|| Fail::Runtime(OFF.into()))?, id)
}

/// One model with the files this app can print.
pub fn model(token: &str, id: &str) -> Res {
    let id = number(id)?;
    let t = thing(token, id)?;
    let files = get(token, &format!("/things/{id}/files"))?;
    let Some(files) = files.as_array() else {
        return sorry(UNREADABLE);
    };
    let (ours_, others): (Vec<_>, Vec<_>) = files.iter().partition(|f| printable(f));
    let mut out = card(&t);
    out["files"] = ours_
        .iter()
        .map(|f| json!({"id": text(&f["id"]), "name": f["name"], "size": f["size"], "picture": ours(&f["thumbnail"])}))
        .collect();
    out["other_files"] = json!(others.len());
    Ok(out)
}

/// Download one file the person picked: its name, and where it came from.
pub fn fetch(token: &str, id: &str, file: &str, to: &mut dyn Write) -> Res<(String, Value)> {
    struct Count<'a>(&'a mut dyn Write, usize);
    impl Write for Count<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let n = self.0.write(b)?;
            self.1 += n;
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.0.flush()
        }
    }
    let m = model(token, id)?;
    let found = m["files"]
        .as_array()
        .and_then(|all| all.iter().find(|f| f["id"] == file));
    let Some(name) = found.and_then(|f| f["name"].as_str()) else {
        return no("that file isn't part of this model");
    };
    let mut to = Count(to, 0);
    let kind = ask(
        &format!("{}/files/{}/download", base(), number(file)?),
        Some(token),
        MAX_FILE,
        &mut to,
    )?;
    if to.1 == 0 || kind == "text/html" || kind == "application/json" {
        return sorry("Thingiverse didn't send the model. Open its page and download it there.");
    }
    Ok((name.into(), m.clone()))
}

pub fn picture(url: &str) -> Res<(Vec<u8>, String)> {
    if !Url::parse(url).is_ok_and(|u| allowed(&u)) {
        return no("that picture isn't from Thingiverse");
    }
    let mut body = Vec::new();
    let kind = ask(url, None, MAX_PICTURE, &mut body)?;
    if !["image/jpeg", "image/png", "image/webp", "image/gif"].contains(&kind.as_str()) {
        return no("that isn't a picture");
    }
    Ok((body, kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_dropped_when_the_host_changes() {
        let from = Url::parse("https://api.thingiverse.com/files/1/download").unwrap();
        let after = |to| follow(&from, to, Some("x")).map(|(_, token)| token);
        assert_eq!(after("https://cdn.thingiverse.com/a.stl"), Ok(None));
        assert_eq!(after("/a.stl"), Ok(Some("x")));
        assert!(after("https://evil.example/a.stl").is_err() && after("//evil.example").is_err());
    }

    #[test]
    fn only_thingiverse_itself() {
        let ok = |u: &str| Url::parse(u).is_ok_and(|u| allowed(&u));
        for u in [
            "https://cdn.thingiverse.com/a.png",
            "https://thingiverse.com/a",
            "https://api.thingiverse.com:443/x",
        ] {
            assert!(ok(u), "{u}");
        }
        for u in [
            "http://cdn.thingiverse.com/a.png",
            "https://a@cdn.thingiverse.com/a.png",
            "https://:p@cdn.thingiverse.com/a.png",
            "https://cdn.thingiverse.com:8443/a",
            "https://thingiverse.com.evil.example/a",
            "https://evil.example\\@thingiverse.com/a",
            "https://evilthingiverse.com/a",
            "https://evil.example/#.thingiverse.com",
            "http://169.254.169.254/x",
            "file:///etc/passwd",
        ] {
            assert!(!ok(u), "{u}");
        }
    }
}
