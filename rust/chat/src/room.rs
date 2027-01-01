//! Tools at work. Whoever starts one gets a number, and asks for what happens until the end. Twin of `Chat` in maker/room.py.
//!
//! In a chat, everything about a call is kept in its folder, so a restart never makes a tool run twice.

use crate::{
    line::{Line, Turn, hold, now},
    work::{Desk, Work},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};
use studio3d_maker::asks;
use studio3d_spools::{
    Fail, Res, journal, keep, no,
    py::{Obj, or_text},
};

struct Run {
    line: Arc<Line>,
    turn: String,
    call: Option<String>,
}

static RUNS: LazyLock<Mutex<HashMap<u64, Run>>> = LazyLock::new(Mutex::default);
static NEXT: AtomicU64 = AtomicU64::new(1);
const BUSY: &str = "still working on the last message; wait or press stop";

/// The name of a chat's turn: one thing at a time changes its model.
pub fn turn_of(desk: &Desk) -> String {
    format!("turn:{}", desk.dir().display())
}

fn log(desk: &Desk) -> PathBuf {
    desk.dir().join("events.jsonl")
}

fn events(desk: &Desk) -> Vec<Value> {
    let all = fs::read_to_string(log(desk)).unwrap_or_default();
    let whole = all.split_inclusive('\n').filter(|l| l.ends_with('\n'));
    whole.filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn kept(desk: &Desk, call: &str) -> Res<PathBuf> {
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if call.is_empty() || call.len() > 120 || !call.chars().all(fine) {
        return no("bad request");
    }
    Ok(desk.dir().join("calls").join(format!("{call}.json")))
}

fn write(path: &Path, d: &Value) -> Res<()> {
    fs::create_dir_all(path.parent().unwrap_or(path))?;
    Ok(keep::write(path, d.to_string(), keep::USUAL)?)
}

/// Calls of days ago are not asked for again.
fn tidy(desk: &Desk) {
    const OLD: Duration = Duration::from_secs(2 * 24 * 3600);
    for e in fs::read_dir(desk.dir().join("calls")).into_iter().flatten().flatten() {
        let age = e
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().unwrap_or_default());
        if age.is_ok_and(|a| a > OLD) {
            fs::remove_file(e.path()).ok(); // another try with the next call
        }
    }
}

fn said(text: impl Into<String>) -> Value {
    json!({"content": [{"type": "text", "text": text.into()}], "error": true})
}

/// How a call from before a restart ended, as its result. It is never run again from here.
fn ended(desk: &Desk, call: &str) -> Res {
    let Ok(body) = fs::read(kept(desk, call)?) else {
        return Ok(said(
            "The app restarted before this began, so nothing was done. Call it again if it is still wanted.",
        ));
    };
    let mut d: Value = serde_json::from_slice(&body).map_err(crate::shape::broken)?;
    if d["result"].is_object() {
        return Ok(d["result"].take());
    }
    let mine: Vec<Value> = events(desk).into_iter().filter(|e| e["call"] == call).collect();
    if let Some(e) = mine.iter().rev().find(|e| e["type"] == "task") {
        return Ok(said(format!(
            "The app restarted while Meshy was working. It is already paid for: call {} again with the same inputs and task {} to pick it up for free. Without the task it would be charged twice.",
            or_text(&d["tool"]),
            or_text(&e["task"])
        )));
    }
    let asked = mine.iter().rev().find(|e| e["type"] == "ask").map(|e| &e["ask"]);
    if asked.is_some_and(|a| !mine.iter().any(|e| e["type"] == "answered" && e["ask"] == *a)) {
        return Ok(said(
            "The app restarted while this waited for the person's yes, so nothing was done. Call it again with the same inputs if it is still wanted.",
        ));
    }
    Ok(said(
        "The app restarted while this was running, so it is unclear if it finished. Look first at what is there now: the current model, the printer or the prints. Repeat it only if it clearly didn't happen. If it cost money or told a printer to do something, ask the person before you repeat it.",
    ))
}

/// Pictures are kept as files and passed on as links, so a long chat stays small.
fn light(w: &Work, b: Value) -> Res {
    if b["type"] != "image" {
        return Ok(b);
    }
    let ext = match b["source"]["media_type"].as_str() {
        Some("image/png") => "png",
        Some("image/jpeg") => "jpg",
        Some("image/webp") => "webp",
        _ => return Ok(json!({"type": "text", "text": "[a picture in a format that can't be shown]"})),
    };
    let data = STANDARD
        .decode(or_text(&b["source"]["data"]))
        .map_err(crate::shape::broken)?;
    Ok(json!({"type": "image", "url": w.seen(&data, ext)?}))
}

/// Runs it, whatever goes wrong inside.
fn safely<T>(go: impl FnOnce() -> Res<T>) -> Res<T> {
    catch_unwind(AssertUnwindSafe(go))
        .unwrap_or_else(|_| Err(Fail::Broken("something went wrong inside the app".into())))
}

fn in_chat(desk: &Desk, line: &Arc<Line>, call: &str, tool: &str, inputs: &Value) -> Value {
    let go = || {
        tidy(desk);
        write(&kept(desk, call)?, &json!({"tool": tool, "at": now()}))?;
        if line.stopped() {
            return Err(Fail::Runtime("The person pressed stop before this ran.".into()));
        }
        let w = Work::new(desk, line.clone())?;
        w.run(tool, inputs)?
            .into_iter()
            .map(|b| light(&w, b))
            .collect::<Res<Vec<Value>>>()
    };
    let r = match safely(go) {
        Ok(content) => json!({"content": content, "error": false}),
        Err(e) => {
            if !line.stopped() {
                journal::note("chat.step", "", &e);
            }
            let why = e.words();
            let from = why.char_indices().rev().nth(2999).map_or(0, |(i, _)| i);
            said(&why[from..])
        }
    };
    let keep = kept(desk, call).and_then(|p| write(&p, &json!({"tool": tool, "at": now(), "result": r})));
    if let Err(e) = keep {
        journal::note("chat.unkept", "", &e);
        eprintln!("a tool's result was not kept: {}", e.words());
    }
    r
}

/// A tool, or one of the steps that the pages and the tests take by themselves, which give back a version.
fn bare(w: &Work, tool: &str, a: &Value) -> Res {
    let none = Obj::new();
    let dict = |k: &str| a[k].as_object().unwrap_or(&none);
    match tool {
        "=adjust" => w.adjust(dict("values")),
        "=by_hand" => w.by_hand(dict("values")),
        "=open" => w.open(&or_text(&a["source"]), dict("params")),
        "=use_upload" => w
            .use_upload(&or_text(&a["name"]), a["longest_mm"].as_f64())
            .map(Value::from),
        _ => w.run(tool, a).map(Value::from),
    }
}

/// Starts a tool, or waits for one that was started before a restart (`again`). Without `call` it is for an agent: it takes no turn,
/// keeps no cards, and a question ends it.
pub fn start(desk: Desk, a: &Value) -> Res {
    let call = a["call"].as_str().map(String::from);
    if let Some(call) = &call {
        kept(&desk, call)?;
    }
    let (tool, inputs, again) = (or_text(&a["tool"]), a["inputs"].clone(), a["again"] == true);
    let cards = call.clone().map(|c| (c, log(&desk)));
    let line = Arc::new(Line::new(call.is_some() || a["wait"] == true, cards));
    line.may(&a["may"], a["spend"] == true);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let turn = turn_of(&desk);
    let same = |r: &Run| r.turn == turn && r.call == call;
    let run = Run {
        line: line.clone(),
        turn: turn.clone(),
        call: if again { None } else { call.clone() },
    };
    let going = again && hold(&RUNS).values().any(same);
    hold(&RUNS).insert(id, run);
    let home = journal::home();
    thread::spawn(move || {
        journal::work_for(home);
        let end = match call {
            Some(call) if again => {
                // whoever asked lost the line, but the tool is at work or waits its turn
                while going
                    && hold(&RUNS)
                        .values()
                        .any(|r| r.turn == turn && r.call.as_ref() == Some(&call))
                {
                    thread::sleep(Duration::from_millis(100));
                }
                let _turn = Turn::of(&turn);
                safely(|| ended(&desk, &call)).unwrap_or_else(|e| said(e.words()))
            }
            Some(call) => {
                let _turn = Turn::of(&turn);
                in_chat(&desk, &line, &call, &tool, &inputs)
            }
            None => match safely(|| bare(&Work::new(&desk, line.clone())?, &tool, &inputs)) {
                Ok(value) => json!({"value": value, "spent": line.spent()}),
                Err(e) => {
                    json!({"kind": journal::kind(&e), "why": e.words(), "ask": line.question(), "spent": line.spent()})
                }
            },
        };
        let mut all = json!({"type": "result"});
        for (k, v) in end.as_object().into_iter().flatten() {
            all[k] = v.clone();
        }
        line.last(all);
        if let Some(r) = hold(&RUNS).get_mut(&id) {
            r.call = None; // it is no longer at work
        }
    });
    Ok(id.into())
}

/// What happened next with one, or null when it stayed quiet. The last thing is its result; after that it is forgotten.
pub fn next(a: &Value) -> Res {
    let id = a["id"].as_u64().unwrap_or_default();
    let Some(line) = hold(&RUNS).get(&id).map(|r| r.line.clone()) else {
        return no("that is over");
    };
    line.may(&a["may"], a["spend"] == true);
    if a["stopped"] == true {
        line.stop();
    }
    let e = line.next(a["seconds"].as_f64().unwrap_or(1.0)).unwrap_or_default();
    if e["type"] == "result" {
        hold(&RUNS).remove(&id);
    }
    Ok(e)
}

/// Stops what is running or queued in a chat, and withdraws its question.
pub fn stop(desk: &Desk) -> Res<()> {
    let turn = turn_of(desk);
    hold(&RUNS)
        .values()
        .filter(|r| r.turn == turn)
        .for_each(|r| r.line.stop());
    for q in asks::pending(&desk.root)?
        .as_array()
        .into_iter()
        .flatten()
        .filter(|q| q["chat"] == *desk.chat)
    {
        asks::answer(&desk.root, &or_text(&q["id"]), false, true).ok(); // the tool may have withdrawn it first
    }
    Ok(())
}

/// Changes the model by hand or opens one, unless a tool is at it.
pub fn by_hand(desk: &Desk, go: impl FnOnce(&Work) -> Res) -> Res {
    let Some(_turn) = Turn::now(turn_of(desk)) else {
        return no(BUSY);
    };
    let line = Arc::new(Line::new(false, Some((String::new(), log(desk)))));
    let w = Work::new(desk, line)?;
    let info = go(&w)?;
    w.card(&info)
}

pub fn made(desk: &Desk) -> Vec<Value> {
    events(desk)
}
