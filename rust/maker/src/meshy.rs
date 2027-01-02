//! Meshy's v2 API: a photo or words become a shape. Starting one spends the person's credits, so that happens only while
//! a `Paying` is held, after a yes. <https://docs.meshy.ai/en/api/v2/image-to-3d>

use crate::{
    costs,
    engines::Folder,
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
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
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

// ---- the moment between paying and having the task's number written down. An update must not fall into it

struct Till {
    held: bool,
    paying: usize,
    paid: Option<Instant>,
}

static TILL: Mutex<Till> = Mutex::new(Till {
    held: false,
    paying: 0,
    paid: None,
});

fn till() -> MutexGuard<'static, Till> {
    TILL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// While on, nothing new is paid for: the app is about to be replaced by a newer one.
pub fn hold(on: bool) {
    till().held = on;
}

pub fn unfinished() -> bool {
    let t = till();
    t.paying > 0 || t.paid.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) // the answer is on its way to the chat's own files
}

/// Held around everything that spends credits, until what it gave back is kept.
pub struct Paying(());

impl Paying {
    pub fn start() -> Res<Self> {
        let mut t = till();
        if t.held {
            return sorry("The app is being updated, so nothing was sent to Meshy or charged. Try again in a minute.");
        }
        t.paying += 1;
        Ok(Self(()))
    }
}

impl Drop for Paying {
    fn drop(&mut self) {
        let mut t = till();
        t.paying -= 1;
        t.paid = Some(Instant::now());
    }
}

/// Waits for a task. Free, and safe to do again.
fn finished(ctx: &Ctx, task: &str, progress: &dyn Fn(i64), stopped: &dyn Fn() -> bool, most: u64, every: f64) -> Res {
    let end = Instant::now() + Duration::from_secs(most);
    let every = env::var("STUDIO3D_MESHY_EVERY")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(every); // for the tests
    let mut misses = 0;
    loop {
        let t = look(ctx, task)?;
        if matches!(
            t["status"].as_str(),
            Some("SUCCEEDED" | "FAILED" | "CANCELED" | "EXPIRED")
        ) {
            costs::settle(ctx, task, &t);
        }
        misses = if t.is_null() { misses + 1 } else { 0 };
        if misses > 5 {
            return sorry("Meshy stopped answering. Nothing is lost: continue the same task later.");
        }
        match t["status"].as_str() {
            Some("SUCCEEDED") => return Ok(t),
            Some(bad @ ("FAILED" | "CANCELED" | "EXPIRED")) => {
                let why = t["task_error"]["message"].as_str().filter(|w| !w.is_empty());
                return sorry(format!(
                    "Meshy couldn't make it: {}",
                    why.map_or(bad.to_lowercase(), String::from)
                ));
            }
            _ => {}
        }
        if stopped() {
            return sorry("Stopped. The Meshy task carries on and can be picked up later.");
        }
        if Instant::now() > end {
            return sorry("Meshy is taking unusually long. Continue the same task later; it won't be charged twice.");
        }
        progress(t["progress"].as_f64().unwrap_or_default() as i64);
        thread::sleep(Duration::from_secs_f64(every));
    }
}

/// Waits for a shape and downloads it.
pub fn wait(ctx: &Ctx, task: &str, to: &Path, progress: &dyn Fn(i64), stopped: &dyn Fn() -> bool) -> Res<()> {
    let t = finished(ctx, task, progress, stopped, 900, 5.0)?;
    download(t["output"]["model_urls"]["glb"].as_str(), "model file", to, 400 << 20)?;
    Ok(())
}

/// Waits for a picture.
pub fn wait_picture(ctx: &Ctx, task: &str, stopped: &dyn Fn() -> bool) -> Res<Vec<u8>> {
    let t = finished(ctx, task, &|_| (), stopped, 300, 3.0)?;
    let d = Folder::new()?;
    let to = d.0.join("picture");
    download(t["output"]["image_urls"][0].as_str(), "picture", &to, 30 << 20)?;
    Ok(fs::read(to)?)
}
