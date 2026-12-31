//! The person's keys for Claude, Meshy and Thingiverse. A key only ever goes to its own service.

use crate::{
    blender, engines,
    web::{self, Lost},
};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    env, fs, io,
    path::PathBuf,
    sync::{LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};
use studio3d_spools::{Ctx, Fail, Res, keep as files, no, py::Obj};

/// (service, where a key can also come from, what a key starts with)
const SERVICES: [(&str, &str, &str); 3] = [
    ("claude", "ANTHROPIC_API_KEY", "sk-ant-"),
    ("meshy", "MESHY_API_KEY", "msy_"),
    ("thingiverse", "THINGIVERSE_TOKEN", ""),
];
/// For when Claude's list can't be read; maker/keys.py and chat.server.ts have the same.
const KNOWN: (&str, &str) = ("claude-opus-5-6", "Claude Opus 5.6");
const HOUR: Duration = Duration::from_secs(3600);

/// by address and key: when it was looked up, and the model
type Seen = HashMap<(String, String), (Instant, Value)>;
static NEWEST: LazyLock<Mutex<Seen>> = LazyLock::new(Mutex::default);

fn file(ctx: &Ctx) -> PathBuf {
    ctx.config.join("maker.json")
}

fn broken(why: impl std::fmt::Display) -> Fail {
    Fail::Broken(format!("the keys file: {why}"))
}

fn load(ctx: &Ctx) -> Res<Obj> {
    match fs::read(file(ctx)) {
        Ok(b) => serde_json::from_slice(&b).map_err(broken),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(broken(e)),
    }
}

pub fn get(ctx: &Ctx, service: &str) -> Res<Option<String>> {
    let Some((_, other, _)) = SERVICES.iter().find(|s| s.0 == service) else {
        return Err(Fail::Missing(service.into()));
    };
    let kept = load(ctx)?.get(service).and_then(Value::as_str).map(String::from);
    let full = |k: &String| !k.is_empty();
    Ok(kept.filter(full).or_else(|| env::var(other).ok().filter(full)))
}

/// Store a key, or remove it when it is empty.
pub fn save(ctx: &Ctx, service: &str, key: &str) -> Res<()> {
    mark(ctx, service, if key.is_empty() { Value::Null } else { key.into() })
}

/// What the app and the agent see. Never a key.
pub fn status(ctx: &Ctx) -> Res {
    let on = load(ctx)?.get("blender") == Some(&Value::Bool(true));
    Ok(json!({
        "claude": {"connected": get(ctx, "claude")?.is_some(), "needs": "a Claude API key from platform.claude.com (paid per use)"},
        "meshy": {"connected": get(ctx, "meshy")?.is_some(), "optional": true,
                  "needs": "a Meshy API key, which needs their Pro plan. Best for faces, animals and characters"},
        "blender": {"connected": on && blender::command(ctx).is_some_and(|c| !c.is_empty()), "optional": true,
                    "needs": "the person's own Blender, open, and its switch on in Settings", "engine": engines::status(ctx),
                    "app": blender::app().is_some() || !blender::here()},
    }))
}

/// Keeps one entry of the file, or removes it.
pub(crate) fn mark(ctx: &Ctx, name: &str, what: Value) -> Res<()> {
    let mut all = load(ctx)?;
    if what.is_null() {
        all.shift_remove(name);
    } else {
        all.insert(name.into(), what);
    }
    let put = || {
        fs::create_dir_all(&ctx.config)?;
        files::write(&file(ctx), serde_json::to_string_pretty(&all)?, files::PRIVATE)
    };
    put().map_err(|e: io::Error| broken(e))
}

pub(crate) fn title(service: &str) -> String {
    let (first, rest) = service.split_at(1);
    first.to_uppercase() + rest
}

/// The same for a key someone pasted: only one that can be right is kept.
pub fn keep(ctx: &Ctx, service: &str, key: &str) -> Res {
    let Some((_, _, start)) = SERVICES.iter().find(|s| s.0 == service) else {
        return no("choose one of ['claude', 'meshy', 'thingiverse']");
    };
    let key = key.trim();
    if !key.is_empty()
        && (!key.starts_with(start) || !key.is_ascii() || key.contains(|c: char| c.is_whitespace() || c.is_control()))
    {
        return no(format!(
            "that doesn't look like a {} key; it should start with {start}",
            title(service)
        ));
    }
    save(ctx, service, key)?;
    Ok(Value::Null)
}

fn base() -> String {
    env::var("ANTHROPIC_BASE_URL").unwrap_or_else(|_| "https://api.anthropic.com".into())
}

/// Claude's list of models: (status, list).
fn models(key: &str) -> Result<(u16, Value), Lost> {
    let base = base();
    let heads = [("x-api-key", key), ("anthropic-version", "2023-06-01")];
    let (status, body) = web::ask("GET", &format!("{base}/v1/models?limit=1000"), &heads, None, 10)?;
    let list = if status < 300 {
        web::json(&body)?["data"].take()
    } else {
        Value::Null
    };
    Ok((status, list))
}

/// The newest Opus this key can use. The list says which line a model is in; it is never guessed from the id.
fn pick(models: &Value) -> Option<Value> {
    let word = |m: &Value, k: &str| m[k].as_str().unwrap_or_default().to_owned();
    let opus = models.as_array()?.iter().filter(|m| {
        let life = m.get("lifecycle").map_or(Some("active"), Value::as_str);
        m["line"] == "opus" && life == Some("active") && m["id"].is_string()
    });
    let newest = opus.reduce(|a, b| {
        if word(b, "created_at") > word(a, "created_at") {
            b
        } else {
            a
        }
    })?;
    let name = Some(word(newest, "display_name")).filter(|n| !n.is_empty());
    Some(json!({"id": newest["id"], "name": name.unwrap_or_else(|| word(newest, "id"))}))
}

fn remember(key: &str, model: &Value) {
    let mut seen = NEWEST.lock().unwrap_or_else(PoisonError::into_inner);
    seen.insert((base(), key.into()), (Instant::now(), model.clone()));
}

/// Looked up once an hour; a failed look keeps the last answer.
pub fn model(key: &str) -> Value {
    let had = NEWEST
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&(base(), key.into()))
        .cloned();
    if let Some((at, m)) = &had
        && at.elapsed() < HOUR
    {
        return m.clone();
    }
    let last = had.map_or_else(|| json!({"id": KNOWN.0, "name": KNOWN.1}), |(_, m)| m);
    match models(key) {
        Ok((status, list)) if status < 300 => {
            let new = pick(&list).unwrap_or(last);
            remember(key, &new);
            new
        }
        _ => last,
    }
}

/// Use the service for real, in a way that costs nothing: {ok, text}, or {refused} for a key it doesn't want.
pub fn test(service: &str, key: &str) -> Value {
    let name = title(service);
    let away = |_: Lost| json!({"ok": false, "text": format!("Can't reach {name}. Check the internet connection")});
    let status = if service == "claude" {
        match models(key) {
            Ok((status, list)) if status < 300 => {
                let Some(m) = pick(&list) else {
                    return json!({"ok": false, "text": "The key works, but this account can't use Claude Opus"});
                };
                remember(key, &m);
                let said = m["name"].as_str().unwrap_or_default();
                return json!({"ok": true, "text": format!("Connected, using {said}"), "model": said});
            }
            Ok((status, _)) => status,
            Err(e) => return away(e),
        }
    } else {
        match crate::meshy::ask(key, "GET", "/openapi/v2/balance", None, 10) {
            Ok((status, body)) if status < 300 => {
                return match web::json(&body) {
                    Ok(b) => {
                        json!({"ok": true, "text": b["balance"].as_i64().map_or_else(|| "Connected".into(), |n| format!("Connected, {} credits left", commas(n)))})
                    }
                    Err(e) => away(e),
                };
            }
            Ok((status, _)) => status,
            Err(e) => return away(e),
        }
    };
    let why = match (service, status) {
        (_, 401) => {
            return json!({"refused": format!("{name} didn't accept that key. Copy it again, or make a new one")});
        }
        ("claude", 403) => "Claude says this key isn't allowed to do that. Make a new key".into(),
        ("meshy", 402) => "The key works, but the Meshy plan has no API access".into(),
        ("meshy", 403) => "Meshy refused this key. Check the limits set on it".into(),
        _ => format!("{name} isn't answering properly right now ({status})"),
    };
    json!({"ok": false, "text": why})
}

fn commas(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::from(if n < 0 { "-" } else { "" });
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
