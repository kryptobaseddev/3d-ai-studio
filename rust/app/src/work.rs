//! Getting a model ready takes minutes. If the app stops in between, it is started again by itself, once.
//!
//! Each piece of work is a small file in the person's folder, _work/<id>.json: what was asked, and how it ended. The page makes up the
//! id, so after a restart it can ask how its own work went, and sending the same work twice does it once.

use crate::{App, Desk, MAIN, features, file_name, hex, hold, json_file, now, some};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
use studio3d_chat::line::Turn;
use studio3d_spools::{Res, journal, keep, no, py::or_text};

/// How long a finished one can still be asked about.
const KEPT: f64 = 24.0 * 3600.0;

#[derive(Default)]
struct Going {
    over: Mutex<bool>,
    ring: Condvar,
}

static GOING: LazyLock<Mutex<HashMap<String, Arc<Going>>>> = LazyLock::new(Mutex::default);
/// What has the app's turn now is done again after a restart.
static AGAIN: AtomicBool = AtomicBool::new(false);

fn path(out: &Path, id: &str) -> Res<PathBuf> {
    let fine = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !(8..=40).contains(&id.len()) || !id.bytes().all(fine) {
        return no("bad request");
    }
    Ok(out.join("_work").join(format!("{id}.json")))
}

/// For the page that asked for it: unknown, working, done with its job, or failed with why.
pub fn how(out: &Path, id: &str) -> Res {
    Ok(match json_file(&path(out, id)?) {
        None => json!({"state": "unknown"}),
        Some(w) => json!({"state": w["state"], "job": w["job"], "error": w["error"]}),
    })
}

fn write(path: &Path, w: &Value) -> Res<()> {
    Ok(keep::write(path, w.to_string(), keep::USUAL)?)
}

/// Does what was asked, and writes down its answer, or why it failed, before it is given.
pub fn work(desk: &Desk, id: Option<&str>, asked: Value) -> Res {
    let id = id.map_or_else(|| hex(8), String::from);
    let (path, key) = (path(&desk.out, &id)?, format!("{}/{id}", desk.home));
    let (mine, mut w) = {
        let mut going = hold(&GOING);
        let old = json_file(&path);
        if let Some(busy) = going.get(&key).cloned() {
            drop(going);
            let over = hold(&busy.over);
            drop(
                busy.ring
                    .wait_while(over, |o| !*o)
                    .unwrap_or_else(PoisonError::into_inner),
            );
            return same(&path);
        }
        if old.as_ref().is_some_and(|o| o["state"] == "done") {
            drop(going);
            return same(&path);
        }
        if let Some(d) = path.parent() {
            fs::create_dir_all(d)?;
        }
        let tries = old.map_or(0, |o| o["tries"].as_i64().unwrap_or(0));
        let k = desk.known();
        let w = json!({"state": "working", "asked": asked, "at": now(), "tries": tries + 1, "user": k.user, "name": k.name,
                       "may": desk.rights()});
        write(&path, &w)?;
        let mine = Arc::new(Going::default());
        going.insert(key.clone(), mine.clone());
        (mine, w)
    };
    let _end = End { mine, key };
    let made = features::printing::again(desk, &asked);
    match &made {
        Ok(plan) => {
            w["state"] = "done".into();
            w["job"] = plan["job"].clone();
            let title: String = some(plan, "name")
                .or(some(plan, "job"))
                .unwrap_or_default()
                .chars()
                .take(200)
                .collect();
            let notice =
                json!({"kind": "ready", "title": title, "home": desk.home, "job": plan["job"], "after": now() + 25.0});
            features::told(desk, "notices.put", json!({"notice": notice}));
        }
        Err(e) => {
            w["state"] = "failed".into();
            w["error"] = e.words().into();
        }
    }
    write(&path, &w)?;
    made
}

/// The same work, asked for again.
fn same(path: &Path) -> Res {
    let w = json_file(path).unwrap_or_default();
    if w["state"] == "done" {
        return Ok(json!({"job": w["job"]}));
    }
    no(some(&w, "error").unwrap_or("that didn't work. Try again"))
}

/// Whatever happens, those who wait for this work hear that it is over.
struct End {
    mine: Arc<Going>,
    key: String,
}

impl Drop for End {
    fn drop(&mut self) {
        hold(&GOING).remove(&self.key);
        *hold(&self.mine.over) = true;
        self.mine.ring.notify_all();
    }
}

/// The app's turn, for work that `recover` does again. An update need not wait for it.
pub struct Holding {
    _turn: Turn,
}

pub fn holding(desk: &Desk) -> Holding {
    let turn = desk.turn();
    AGAIN.store(true, Ordering::SeqCst);
    Holding { _turn: turn }
}

impl Drop for Holding {
    fn drop(&mut self) {
        AGAIN.store(false, Ordering::SeqCst);
    }
}

pub fn cut_off_safely() -> bool {
    AGAIN.load(Ordering::SeqCst)
}

/// Every person's folder name.
pub fn homes(out: &Path) -> Vec<String> {
    let others = fs::read_dir(out.join("_people")).into_iter().flatten().flatten();
    let others = others.filter(|e| e.path().is_dir()).map(|e| file_name(e.path()));
    std::iter::once(MAIN.to_string()).chain(others).collect()
}

/// Once, when the app starts: carries on with what a restart cut off, one after another.
pub fn recover(app: &Arc<App>) {
    let mut left = vec![];
    for home in homes(&app.out) {
        let Ok(out) = app.folder(&home) else {
            continue;
        };
        for e in fs::read_dir(out.join("_work")).into_iter().flatten().flatten() {
            let path = e.path();
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok());
            let Some(mut w) = json_file(&path).filter(|w| w["at"].is_number()) else {
                if old.is_some_and(|d| d.as_secs_f64() > KEPT) {
                    fs::remove_file(path).ok();
                }
                continue;
            };
            let at = w["at"].as_f64().unwrap_or(0.0);
            if w["state"] != "working" {
                if now() - at > KEPT {
                    fs::remove_file(path).ok();
                }
            } else if w["tries"].as_i64().unwrap_or(0) >= 2 {
                // it may well be what stopped the app
                w["state"] = "failed".into();
                w["error"] =
                    "The app stopped twice while getting this ready, so it gave up. Try a smaller or simpler model."
                        .into();
                write(&path, &w).ok();
            } else {
                let id = file_name(&path).trim_end_matches(".json").to_string();
                left.push((at, home.clone(), id, w));
            }
        }
    }
    if left.is_empty() {
        return;
    }
    left.sort_by(|a, b| a.0.total_cmp(&b.0));
    let app = app.clone();
    thread::spawn(move || {
        for (_, home, id, w) in left {
            let may: Vec<String> = crate::each(&w["may"]).map(or_text).collect();
            let go = || {
                let desk = app.desk(&home, &may.join(","), &or_text(&w["user"]), &or_text(&w["name"]))?;
                desk.enter()?;
                work(&desk, Some(&id), w["asked"].clone())
            };
            // written down for the page; the next one still gets its turn
            match go() {
                Ok(_) => {
                    journal::line("models.again", &json!({}));
                    eprintln!("made ready again after a restart: {id}");
                }
                Err(e) => {
                    journal::line("models.again_failed", &json!({"error": journal::kind(&e)}));
                    eprintln!("making {id} ready again failed: {}", e.words());
                }
            }
        }
    });
}
