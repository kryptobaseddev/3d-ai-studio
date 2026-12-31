//! Meshy's v2 API: a photo or words become a shape. Starting one spends the person's credits, so Python calls that only inside
//! `meshy.paying`, after a yes. <https://docs.meshy.ai/en/api/v2/image-to-3d>

use crate::{
    keys,
    web::{self, Lost},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};
use studio3d_spools::{Ctx, Fail, Res, no};

const PICTURE_MODEL: &str = "nano-banana-3";

fn base() -> String {
    env::var("STUDIO3D_MESHY_URL").unwrap_or_else(|_| "https://api.meshy.ai".into())
}

pub fn ask(key: &str, method: &str, path: &str, body: Option<&Value>, seconds: u64) -> Result<(u16, Vec<u8>), Lost> {
    let head = [("Authorization", &*format!("Bearer {key}"))];
    web::ask(method, &(base() + path), &head, body, seconds)
}

fn sorry<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Runtime(why.into()))
}

/// Its answer. The outer error is a plain no, which is final; the inner one is a connection that failed.
fn http(ctx: &Ctx, method: &str, path: &str, body: Option<&Value>) -> Res<Result<Value, Lost>> {
    let Some(key) = keys::get(ctx, "meshy")? else {
        return sorry("Meshy isn't connected. The person can add a Meshy key in settings.");
    };
    let (status, got) = match ask(&key, method, path, body, 60) {
        Ok(x) => x,
        Err(e) => return Ok(Err(e)),
    };
    match status {
        200..300 => Ok(web::json(&got)),
        401 => sorry("Meshy didn't accept the key."),
        402 => sorry("Meshy says there aren't enough credits, or the plan has no API access."),
        403 => sorry("Meshy's content rules blocked this picture or description."),
        429 => sorry("Meshy is busy; try again in a minute."),
        _ => {
            let said = String::from_utf8_lossy(&got[..got.len().min(300)]).replace(&key, "[key]");
            sorry(format!("Meshy refused the request ({status}): {said}"))
        }
    }
}

pub fn balance(ctx: &Ctx) -> Value {
    match http(ctx, "GET", "/openapi/v2/balance", None) {
        Ok(Ok(mut b)) => b["balance"].take(),
        _ => Value::Null,
    }
}

fn photo_in(path: &str) -> Res<String> {
    let raw = fs::read(path).map_err(|e| Fail::Broken(e.to_string()))?;
    Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(raw)))
}

fn first(words: &str, most: usize) -> String {
    words.chars().take(most).collect()
}

/// Spends credits.
pub fn start(ctx: &Ctx, photo: Option<&str>, words: Option<&str>) -> Res {
    let mut body = json!({"ai_model": "latest", "should_texture": false, "target_formats": ["glb"], "should_remesh": true, "target_polycount": 200_000});
    let path = if let Some(photo) = photo.filter(|p| !p.is_empty()) {
        body["image_url"] = photo_in(photo)?.into();
        "/openapi/v2/image-to-3d"
    } else {
        body["prompt"] = first(words.unwrap_or_default(), 800).into();
        "/openapi/v2/text-to-3d"
    };
    begin(ctx, path, &body)
}

/// Spends credits: a new picture, or a changed one.
pub fn start_picture(ctx: &Ctx, words: &str, photo: Option<&str>) -> Res {
    let mut body =
        json!({"ai_model": PICTURE_MODEL, "prompt": first(words, 2000), "aspect_ratio": "1:1", "background": "opaque"});
    let path = if let Some(photo) = photo.filter(|p| !p.is_empty()) {
        body["reference_image_urls"] = json!([photo_in(photo)?]);
        "/openapi/v2/image-to-image"
    } else {
        "/openapi/v2/text-to-image"
    };
    begin(ctx, path, &body)
}

/// Sent once: a lost answer may still have been charged.
fn begin(ctx: &Ctx, path: &str, body: &Value) -> Res {
    match http(ctx, "POST", path, Some(body))? {
        Ok(r) => {
            let task = [&r["id"], &r["result"]].into_iter().find(|t| !t.is_null() && **t != "");
            match task {
                Some(t) if t.is_string() => Ok(t.clone()),
                _ => sorry("Meshy started something but gave no task number; check meshy.ai."),
            }
        }
        Err(e) => {
            let why = match e {
                Lost::Away(why) => why,
                Lost::Garbled => "unreadable answer".into(),
            };
            sorry(format!(
                "The connection to Meshy dropped while starting. It may have been charged: check meshy.ai before trying again ({why})."
            ))
        }
    }
}

/// How a task is doing. Null when Meshy couldn't be reached this time.
pub fn look(ctx: &Ctx, task: &str) -> Res {
    if !task.contains(|c| c != '-') || !task.chars().all(|c| c == '-' || c.is_ascii_alphanumeric()) {
        return no("that isn't a Meshy task number");
    }
    Ok(http(ctx, "GET", &format!("/openapi/v2/tasks/{task}"), None)?.unwrap_or(Value::Null))
}

/// What a task made, into a file. Free, and safe to do again.
pub fn download(url: Option<&str>, what: &str, to: &Path, most: u64) -> Res {
    let Some(url) = url.filter(|u| u.starts_with("https://") || u.starts_with(&(base() + "/"))) else {
        return sorry(format!("Meshy finished but gave no {what}."));
    };
    let lost = || {
        Fail::Runtime(format!(
            "The {what} is made, but downloading it failed. Continue the same task to try again for free."
        ))
    };
    let mut answer = web::open(url).map_err(|_| lost())?;
    if !answer.status().is_success() {
        return Err(lost());
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = Path::new(&part);
    let disk = |e: io::Error| Fail::Broken(e.to_string());
    let mut file = File::create(part).map_err(disk)?;
    let all = answer.body_mut().with_config().limit(u64::MAX).reader();
    let got = io::copy(&mut all.take(most + 1), &mut file);
    let done = match got {
        Ok(n) if n > most => sorry(format!("Meshy's {what} is too big.")),
        Ok(_) => fs::rename(part, to).map_err(disk),
        Err(_) => Err(lost()),
    };
    if done.is_err() {
        fs::remove_file(part).ok();
    }
    done.map(|()| Value::Null)
}
