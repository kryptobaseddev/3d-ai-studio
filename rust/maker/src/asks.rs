//! Yes or no questions only the person can answer (maker/asks.py). Each is bound to a digest of exactly what would be done.

use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};
use studio3d_spools::{Fail, Res, keep};

const OPEN_FOR: f64 = 30.0 * 60.0;

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

fn broken(e: io::Error) -> Fail {
    Fail::Broken(e.to_string())
}

fn folder(root: &Path) -> Res<PathBuf> {
    let d = root.join("_asks");
    fs::create_dir_all(&d).map_err(broken)?;
    Ok(d)
}

fn path(root: &Path, id: &str) -> Res<PathBuf> {
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err(Fail::Value("unknown question".into()));
    }
    Ok(folder(root)?.join(format!("{id}.json")))
}

fn write(root: &Path, a: &Value) -> Res<()> {
    let at = path(root, a["id"].as_str().unwrap_or_default())?;
    keep::write(&at, a.to_string(), keep::USUAL).map_err(broken)
}

/// Every question, oldest first. Those nobody answered in time are cleared away.
fn all(root: &Path) -> Res<Vec<Value>> {
    let mut out = vec![];
    for f in fs::read_dir(folder(root)?).map_err(broken)? {
        let at = f.map_err(broken)?.path();
        if at.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let a: Value =
            serde_json::from_slice(&fs::read(&at).map_err(broken)?).map_err(|e| Fail::Value(e.to_string()))?;
        if now() - a["made"].as_f64().unwrap_or(0.0) > OPEN_FOR {
            fs::remove_file(&at).map_err(broken)?;
        } else {
            out.push(a);
        }
    }
    let made = |a: &Value| a["made"].as_f64().unwrap_or(0.0);
    out.sort_by(|a, b| made(a).total_cmp(&made(b)));
    Ok(out)
}

pub fn pending(root: &Path) -> Res {
    let _turn = turn();
    let shown =
        |a: Value| json!({"id": a["id"], "chat": a["chat"], "text": a["text"], "cost": a["cost"], "made": a["made"]});
    Ok(all(root)?
        .into_iter()
        .filter(|a| a["state"] == "waiting")
        .map(shown)
        .collect())
}

/// The matching yes, used up if `once`: {yes}. Or the open question: {ask, new}.
pub fn claim(root: &Path, chat: &str, text: &str, what: &str, cost: &Value, once: bool) -> Res {
    let _turn = turn();
    let mut mine: Vec<_> = all(root)?
        .into_iter()
        .filter(|a| a["chat"] == chat && a["what"] == what)
        .collect();
    if let Some(a) = mine.iter_mut().find(|a| a["state"] == "yes") {
        if once {
            a["state"] = "used".into();
            write(root, a)?;
        }
        return Ok(json!({"yes": a}));
    }
    if let Some(a) = mine.iter().find(|a| a["state"] == "waiting") {
        return Ok(json!({"ask": a, "new": false}));
    }
    let id = uuid::Uuid::new_v4().simple().to_string()[16..].to_string();
    let a =
        json!({"id": id, "chat": chat, "text": text, "cost": cost, "what": what, "made": now(), "state": "waiting"});
    write(root, &a)?;
    Ok(json!({"ask": a, "new": true}))
}

pub fn state(root: &Path, id: &str) -> Res {
    match fs::read(path(root, id)?) {
        Ok(b) => Ok(serde_json::from_slice::<Value>(&b).map_err(|e| Fail::Value(e.to_string()))?["state"].take()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok("expired".into()),
        Err(e) => Err(broken(e)),
    }
}

/// Called only by the page's button, and to withdraw a question when a chat stops.
pub fn answer(root: &Path, id: &str, yes: bool, only_waiting: bool) -> Res {
    let _turn = turn();
    let a = all(root)?
        .into_iter()
        .find(|a| a["id"] == id && (!only_waiting || a["state"] == "waiting"));
    let mut a = a.ok_or_else(|| Fail::Value("that question is no longer open".into()))?;
    a["state"] = if yes { "yes" } else { "no" }.into();
    write(root, &a)?;
    Ok(a)
}
