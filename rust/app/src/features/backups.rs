//! A backup of everything each night, and going back to one. docs/UPDATES.md, "Backups".
//!
//! The updater beside the app makes the copy and puts it back (rust/updater), because the app can't reach the place where backups are kept.
//! The app goes on meanwhile. A database that is being written to can't be copied as a file, so `still` puts a whole copy of each beside
//! them first.

use super::{
    told,
    updates::{self, helper, why_of},
};
use crate::{
    App, Request, Said,
    agents::{Call, Out},
    each, file_name, hold, json_file, now, runtime,
};
use chrono::{Local, NaiveDateTime, TimeDelta, TimeZone, Timelike};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};
use studio3d_spools::{
    Ctx, Fail, Res, journal, keep, no,
    py::{or_text, truthy},
    store,
};

const KEEPS: [i64; 4] = [3, 7, 14, 30];
/// Seconds after a failed one.
const AGAIN: f64 = 3600.0;
/// The updater knows this name.
const STILL: &str = ".copy";

/// What the updater copies: the whole volume.
fn root() -> PathBuf {
    let set = env::var_os("STUDIO3D_DATA").filter(|v| !v.is_empty());
    set.map_or_else(|| "/data".into(), PathBuf::from)
}

fn path(ctx: &Ctx) -> PathBuf {
    ctx.config.join("backups.json")
}

fn wanted(ctx: &Ctx) -> Value {
    let (mut w, kept) = (
        json!({"on": true, "hour": 3, "keep": 7}),
        json_file(&path(ctx)).unwrap_or_default(),
    );
    for k in ["on", "hour", "keep"] {
        if let Some(v) = kept.get(k) {
            w[k] = v.clone();
        }
    }
    w
}

/// Has the hour passed since the last one? A night when the app was off is made up for.
pub fn due(at: NaiveDateTime, w: &Value, last: f64) -> bool {
    let hour = w["hour"].as_u64().unwrap_or(3) as u32;
    let Some(mut then) = at.date().and_hms_opt(hour, 0, 0) else {
        return false;
    };
    if at.hour() < hour {
        then -= TimeDelta::days(1);
    }
    let then = Local
        .from_local_datetime(&then)
        .earliest()
        .map(|t| t.timestamp() as f64);
    truthy(&w["on"]) && then.is_some_and(|t| last < t)
}

// ---- databases

fn is_database(p: &Path) -> bool {
    let mut b = [0; 16];
    File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && b == *b"SQLite format 3\0"
}

fn databases(top: &Path) -> Vec<PathBuf> {
    let (mut out, mut left) = (vec![], vec![top.to_path_buf()]);
    while let Some(d) = left.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let (p, Ok(kind)) = (e.path(), e.file_type()) else {
                continue;
            };
            if kind.is_dir() {
                if d != top || file_name(&p) != STILL {
                    left.push(p);
                }
            } else if kind.is_file() && file_name(&p).ends_with(".db") && is_database(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// A whole copy of every database, under its own name in STILL. Whoever writes to one meanwhile isn't kept waiting.
pub fn still(top: &Path) -> Res<()> {
    use std::os::unix::fs::DirBuilderExt;
    let to = top.join(STILL);
    fs::remove_dir_all(&to).ok();
    fs::DirBuilder::new().mode(0o700).create(&to)?;
    for p in databases(top) {
        let new = to.join(p.strip_prefix(top).unwrap_or(&p));
        if let Some(d) = new.parent() {
            fs::create_dir_all(d)?;
        }
        store::copy(&p, &new)?;
        if crate::log::is_log(&p) {
            crate::log::copied(&new);
        }
    }
    Ok(())
}

// ---- making one

#[derive(Default)]
struct State {
    busy: bool,
    why: Option<String>,
    tried: f64,
}

static NOW: Mutex<State> = Mutex::new(State {
    busy: false,
    why: None,
    tried: 0.0,
});

/// Marks that one is being made. False: one already is.
fn claim() -> Res<bool> {
    let mut s = hold(&NOW);
    if s.busy {
        return Ok(false);
    }
    if updates::busy() {
        return runtime("an update or a restore is under way. Try again after it");
    }
    *s = State {
        busy: true,
        why: None,
        tried: now(),
    };
    Ok(true)
}

/// Makes one; `claim` came before.
fn go(app: &Arc<App>) {
    let tell = |what: Value| {
        if let Ok(desk) = app.own_desk() {
            told(&desk, "notices.app", json!({"kind": "backup", "what": what}));
        }
    };
    let why = match make(&app.ctx) {
        Ok(None) => {
            let seconds = now() - hold(&NOW).tried;
            journal::line("backups.finished", &json!({"seconds": seconds}));
            tell(Value::Null);
            None
        }
        Ok(why) => {
            journal::line("backups.failed", &json!({}));
            tell("failed".into());
            why
        }
        Err(e) => {
            journal::line("backups.failed", &json!({"error": journal::kind(&e)}));
            eprintln!("the backup failed: {}", e.words());
            tell("failed".into());
            Some("The backup didn't work. Is the disk full?".into())
        }
    };
    fs::remove_dir_all(root().join(STILL)).ok();
    let mut s = hold(&NOW);
    s.why = why;
    s.busy = false;
}

fn make(ctx: &Ctx) -> Res<Option<String>> {
    if !root().is_dir() {
        return runtime("there is no data folder");
    }
    still(&root())?;
    let s = helper(&format!("copy {}", wanted(ctx)["keep"]));
    if let Some(s) = s.filter(|s| s["state"] != "copying") {
        return runtime(format!("the updater is busy ({})", or_text(&s["state"])));
    }
    let mut lost = 0;
    while lost < 30 {
        match helper("status") {
            None => lost += 1, // it may be starting again
            Some(s) if s["state"] == "copying" => lost = 0,
            Some(s) => {
                let done = &s["copied"];
                if truthy(&done["ok"]) {
                    return Ok(None);
                }
                let from = if truthy(&done["why"]) { done } else { &s };
                return Ok(Some(why_of(from, "it was interrupted")));
            }
        }
        crate::rest(1.0);
    }
    Ok(Some("The updater stopped before the backup was made.".into()))
}

fn begin(app: &Arc<App>) -> Res<()> {
    if helper("status").is_none_or(|h| h["copies"].is_null()) {
        return runtime("the updater isn't running, so no backup can be made");
    }
    if claim()? {
        let app = app.clone();
        thread::spawn(move || go(&app));
    }
    Ok(())
}

fn is_nightly(c: &Value) -> bool {
    or_text(&c["name"]).starts_with("copy-")
}

fn night(app: &Arc<App>) -> Res<()> {
    let Some(s) = helper("status").filter(|s| s["copies"].is_array()) else {
        return Ok(());
    };
    let last = each(&s["copies"])
        .filter(|c| is_nightly(c))
        .filter_map(|c| c["at"].as_f64());
    let rested = now() - hold(&NOW).tried > AGAIN;
    if !updates::busy()
        && rested
        && due(Local::now().naive_local(), &wanted(&app.ctx), last.fold(0.0, f64::max))
        && claim()?
    {
        go(app);
    }
    Ok(())
}

/// `copies` is null where there is no updater that can do this.
fn show(ctx: &Ctx) -> Value {
    let s = helper("status").unwrap_or_default();
    let (copies, done) = (&s["copies"], &s["copied"]);
    let last = each(copies).find(|c| is_nightly(c)).map(|c| c["at"].clone());
    let old = |at: &Value| last.as_ref().and_then(Value::as_f64) >= at.as_f64();
    let (mut going, mut stayed) = (Value::Null, None);
    if let Some((state, why)) = updates::going_back() {
        if state.is_empty() {
            stayed = why;
        } else {
            going = json!({"state": state, "for": why});
        }
    }
    if s["state"] == "restoring" {
        going = json!({"state": "installing", "for": null}); // also when we are the app that came back
    }
    let kind = |c: &Value| {
        let mut c = c.clone();
        c["kind"] = match or_text(&c["name"]).split('-').next() {
            Some("copy") => "made".into(),
            Some("before") => "update".into(),
            Some("undo") => "restore".into(),
            _ => Value::Null,
        };
        c
    };
    let n = hold(&NOW);
    let failed = n.why.clone().or_else(|| {
        let bad = truthy(&done["why"]) && !(last.is_some() && old(&done["at"]));
        bad.then(|| why_of(done, ""))
    });
    let mut out = json!({
        "copies": copies.as_array().map(|all| all.iter().map(kind).collect::<Vec<_>>()), "last": last, "busy": n.busy,
        "why": if n.busy { None } else { failed }, "restored": if truthy(&s["restored"]) { s["restored"].clone() } else { Value::Null }});
    for (k, v) in wanted(ctx).as_object().into_iter().flatten() {
        out[k] = v.clone();
    }
    out["restoring"] = going;
    out["stayed"] = stayed.into();
    out
}

fn set(ctx: &Ctx, d: &Value) -> Res<()> {
    let mut w = wanted(ctx);
    if let Some(on) = d.get("on") {
        w["on"] = (*on == true).into();
    }
    if let Some(hour) = d.get("hour") {
        if !hour.as_i64().is_some_and(|h| (0..24).contains(&h)) {
            return no("choose an hour from 0 to 23");
        }
        w["hour"] = hour.clone();
    }
    if let Some(n) = d.get("keep") {
        if !n.as_i64().is_some_and(|n| KEEPS.contains(&n)) {
            return no("choose how many to keep");
        }
        w["keep"] = n.clone();
    }
    keep::write(&path(ctx), w.to_string(), keep::USUAL)?;
    Ok(())
}

fn restore(r: &Request, name: &Value) -> Res<()> {
    r.desk.need("admin")?;
    let s = helper("status").unwrap_or_default();
    let Some(name) = each(&s["copies"]).map(|c| &c["name"]).find(|n| *n == name) else {
        return no("that backup is gone");
    };
    if hold(&NOW).busy || updates::busy() {
        return runtime("a backup or an update is under way. Try again after it");
    }
    updates::restore(&r.desk.app, &or_text(name))
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let what = asked.split_once(" /api/backups").filter(|_| !private)?;
    let ctx = r.desk.ctx();
    let done = match what {
        ("GET", "") => Ok(()),
        ("POST", "") => r.json().and_then(|d| set(ctx, &d)),
        ("POST", "/now") => begin(&r.desk.app),
        // no private address and no tool, as with installing: it takes away what was made since
        ("POST", "/restore") => r.json().and_then(|d| restore(r, &d["name"])),
        ("POST", "/cancel") => {
            updates::stop_going_back();
            Ok(())
        }
        _ => return None,
    };
    Some(done.map(|()| show(ctx).into()))
}

pub fn start(app: &Arc<App>) {
    if helper("status").is_none() && !root().is_dir() {
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        fs::remove_dir_all(root().join(STILL)).ok(); // a restart cut one off
        crate::rest(90.0); // the app's own start comes first
        loop {
            if let Err(e) = night(&app) {
                journal::line("backups.failed", &json!({"error": journal::kind(&e)}));
                eprintln!("the nightly backup: {}", Fail::words(&e));
            }
            crate::rest(300.0);
        }
    });
}

pub fn tool(c: &Call, name: &str, _: &studio3d_spools::py::Obj) -> Option<Res<Out>> {
    let ctx = c.desk.ctx();
    Some(match name {
        "backups" => {
            let mut s = show(ctx);
            let at = c.page("/settings/system");
            s["to_restore"] = format!("An admin presses Restore at {at}. There is no tool for it.").into();
            Ok(s.into())
        }
        "backup_now" => begin(&c.desk.app).map(|()| show(ctx).into()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missed_night_is_made_up_for() {
        let at = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap();
        let when = |s: &str| Local.from_local_datetime(&at(s)).unwrap().timestamp() as f64;
        let w = json!({"on": true, "hour": 3, "keep": 7});
        assert!(due(at("2026-12-31 03:00"), &w, when("2026-12-30 03:01")));
        assert!(!due(at("2026-12-31 02:59"), &w, when("2026-12-30 03:01")));
        assert!(due(at("2026-12-31 02:59"), &w, when("2026-12-29 03:01")));
        assert!(!due(at("2026-12-31 12:00"), &json!({"on": false, "hour": 3}), 0.0));
    }
}
