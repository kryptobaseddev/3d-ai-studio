//! Following the printers while the app runs: twin of the lower half of harness/studio3d/spools/track.py. One thread for each
//! saved printer, on the connection that the rest of the app shares.

use crate::{now, told};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
    time::Duration,
};
use studio3d_printers::{
    notices::{BUSY, CANCELED, has_said},
    saved::Printers,
};
use studio3d_spools::{
    Ctx, Fail, Res, journal, keep,
    py::{Obj, at, int, text, truthy},
    store, track,
};

/// Each printer's problems and state, so that a restart neither repeats nor misses one.
const SEEN: &str = "log-seen.json";
/// More lines than this at once is a flood; the log would drop them too.
const MOST: usize = 200;

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn word<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

// ---- the activity log

/// Lines for the activity log, which is written by harness/studio3d/journal.py: [code, fields]. An error is only its kind, never its
/// words, which could name someone.
#[derive(Default)]
pub struct Lines(Vec<Value>);

impl Lines {
    fn say(&mut self, code: &str, printer: &str, fields: Value) {
        let mut all = Obj::from_iter([("printer".into(), printer.into())]);
        if let Value::Object(f) = fields {
            all.extend(f);
        }
        self.0.push(json!([code, all]));
    }

    fn wrong(&mut self, code: &str, printer: &str, why: &Fail) {
        self.say(code, printer, json!({"error": journal::kind(why)}));
    }

    pub fn into_value(self) -> Value {
        self.0.into()
    }
}

#[derive(Clone, Default)]
struct Was {
    problems: Obj,
    state: String,
    layer: Value,
    minutes: Value,
}

/// What each printer said the last time.
static WAS: LazyLock<Mutex<HashMap<(PathBuf, String), Was>>> = LazyLock::new(Mutex::default);

/// The app has started: only what is in the file is known.
pub fn again(ctx: &Ctx) {
    hold(&WAS).retain(|(config, _), _| *config != ctx.config);
}

fn seen(ctx: &Ctx) -> Obj {
    let d: Option<Obj> = fs::read(ctx.config.join(SEEN))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let whole = |v: &Value| v["problems"].is_object() && v.get("state").is_some();
    d.filter(|d| d.values().all(whole)).unwrap_or_default()
}

/// What `told::look` doesn't tell: problems that come and go, pauses, and how much a printer says about a print.
fn log(ctx: &Ctx, name: &str, raw: &Obj, s: &Value, new: &Value, out: &mut Lines) {
    if !has_said(s) {
        return;
    }
    let state = word(s, "state");
    let mut all = hold(&WAS);
    let was = all.entry((ctx.config.clone(), name.into())).or_insert_with(|| {
        let old = seen(ctx);
        let old = at(&old, name);
        Was {
            problems: old["problems"].as_object().cloned().unwrap_or_default(),
            state: word(old, "state").into(),
            ..Was::default()
        }
    });
    let mut new = new.as_str();
    if new == Some("prints.started") && ["PREPARE", "SLICING"].contains(&&*was.state) {
        new = None; // the same print got its name only now
    }
    if new == Some("prints.started") && BUSY.contains(&&*was.state) {
        out.say("prints.ended", name, json!({}));
    }
    if let Some(new) = new {
        out.say(new, name, json!({}));
    }
    let problems: Obj = list(&s["problems"])
        .filter(|p| !CANCELED.contains(&word(p, "code")))
        .map(|p| (text(&p["code"]), p["level"].clone()))
        .collect();
    for (code, level) in problems.iter().filter(|(c, _)| !was.problems.contains_key(*c)) {
        out.say("printer.problem", name, json!({"problem": code, "level": level}));
    }
    for code in was.problems.keys().filter(|c| !problems.contains_key(*c)) {
        out.say("printer.cleared", name, json!({"problem": code}));
    }
    if state == "PAUSE" && was.state != "PAUSE" {
        out.say("prints.paused", name, json!({}));
    }
    if new == Some("prints.started") {
        (was.layer, was.minutes) = (Value::Null, Value::Null);
    }
    if let Some(new) = new {
        let mut zones = vec![];
        for u in list(&at(raw, "ams")["ams"]) {
            match u["zone_info"].as_array().filter(|z| !z.is_empty()) {
                Some(z) => zones.extend(z),
                None => zones.push(u),
            }
        }
        let has = |k| !at(raw, k).is_null();
        let any = |k: &str| zones.iter().any(|z| !z[k].is_null());
        out.say(
            "prints.report",
            name,
            json!({"when": if new == "prints.started" { "start" } else { "end" }, "last_layer": was.layer, "last_minutes_left": was.minutes,
                   "layer": has("layer_num"), "layers": has("total_layer_num"), "minutes_left": has("mc_remaining_time"),
                   "percent": has("mc_percent"), "humidity": any("humidity_raw"), "drying": any("dry_time")}),
        );
    }
    if BUSY.contains(&state) {
        for (to, k) in [(&mut was.layer, "layer"), (&mut was.minutes, "minutes_left")] {
            if !s[k].is_null() {
                *to = s[k].clone();
            }
        }
    }
    if problems != was.problems || state != was.state {
        let mut d = seen(ctx);
        d.insert(name.into(), json!({"problems": problems, "state": state}));
        // a log that repeats itself after a restart is better than none
        keep::write(&ctx.config.join(SEEN), Value::from(d).to_string(), keep::PRIVATE).ok();
    }
    (was.problems, was.state) = (problems, state.into());
}

// ---- one report

/// The name the filament records use for a slot of the tidy report.
fn slot_key(f: &Value) -> String {
    match int(&f["unit"]) {
        Some(u @ 247..=255) => format!("ext:{u}"),
        _ => format!("{}:{}", text(&f["unit"]), text(&f["slot"])),
    }
}

fn missed(name: &str, r: Res<()>, out: &mut Lines) {
    if let Err(e) = r {
        // telling a phone must not stop the counting
        out.wrong("notifications.missed", name, &e);
        eprintln!("notices for {name}: {e:?}");
    }
}

/// Everything that follows from one report: `raw` is all of it, `s` the tidy one.
pub fn look(ctx: &Ctx, name: &str, raw: &Obj, s: &Value, away: f64, out: &mut Lines) -> Res<()> {
    let new = told::look(ctx, name, s, now());
    missed(name, new.map(|new| log(ctx, name, raw, s, &new, out)), out);
    let active: Vec<String> = list(&s["filaments"])
        .filter(|f| truthy(&f["active"]))
        .map(slot_key)
        .collect();
    let who = json!(name);
    track::observe(ctx, &who, raw, &json!(active))?;
    match store::sync(ctx, &who, raw) {
        Ok(_) | Err(Fail::Runtime(_)) => (), // no filament news in the report yet
        Err(e) => return Err(e),
    }
    let r = counted(ctx, name, raw, s.clone()).and_then(|s| told::also(ctx, name, &s, now(), away));
    missed(name, r, out);
    Ok(())
}

/// With what our own count says is left, for spools the printer can't measure. Only for a slot where we know which spool is in it.
pub fn counted(ctx: &Ctx, name: &str, raw: &Obj, mut s: Value) -> Res {
    let held = store::in_slots(ctx, &json!(name))?;
    let two = list(at(raw, "vir_slot")).count() > 1; // then the report doesn't say which holder it means
    for f in s["filaments"].as_array_mut().into_iter().flatten() {
        let holder = int(&f["unit"]).is_some_and(|u| u >= 247);
        if !truthy(&f["loaded"]) || !f["remaining_percent"].is_null() || two && holder {
            continue;
        }
        let spool = &held[slot_key(f)];
        if !truthy(spool) {
            continue;
        }
        let spool = store::get(ctx, spool)?;
        if !truthy(&spool["bambu_tag"]) {
            f["left_g"] = spool["left_g"].clone();
            f["spool"] = spool["id"].clone();
        }
    }
    Ok(s)
}

// ---- while the app runs

/// A switch that wakes everyone who waits for it.
#[derive(Default)]
struct Stop(Mutex<bool>, Condvar);

impl Stop {
    fn on(&self) -> bool {
        *hold(&self.0)
    }

    fn wait(&self, secs: u64) {
        let stopped = hold(&self.0);
        drop(self.1.wait_timeout_while(stopped, Duration::from_secs(secs), |s| !*s));
    }

    fn set(&self) {
        *hold(&self.0) = true;
        self.1.notify_all();
    }
}

struct Watch {
    ctx: Ctx,
    away: f64,
    stop: Stop,
    lines: Mutex<Vec<Value>>,
    news: Condvar,
}

static WATCHES: LazyLock<Mutex<HashMap<String, Arc<Watch>>>> = LazyLock::new(Mutex::default);

impl Watch {
    fn tell(&self, how: impl FnOnce(&mut Lines)) {
        let mut new = Lines::default();
        how(&mut new);
        let mut lines = hold(&self.lines);
        lines.extend(new.0);
        lines.truncate(MOST);
        self.news.notify_all();
    }

    fn gone(&self, name: &str, out: &mut Lines) {
        missed(name, told::also(&self.ctx, name, &Value::Null, now(), self.away), out);
    }

    fn follow(&self, name: &str) {
        let mut wait = 60;
        while !self.stop.on() {
            match Printers::of(&self.ctx).link(name) {
                Err(Fail::Value(_)) => return, // no longer a saved printer
                Err(e) => self.tell(|out| {
                    // switched off or out of reach
                    out.wrong("printer.lost", name, &e);
                    self.gone(name, out);
                }),
                Ok(link) => {
                    wait = 60;
                    self.tell(|out| out.say("printer.connected", name, json!({})));
                    let mut seen = -1;
                    let mut well = Ok(());
                    while well.is_ok() && link.online() && !self.stop.on() {
                        let version = i64::try_from(link.wait_change(seen, Duration::from_secs(25))).unwrap_or(0);
                        if version != seen {
                            seen = version;
                            let (raw, s) = (link.raw(), link.summary());
                            let raw = raw.as_object().cloned().unwrap_or_default();
                            self.tell(|out| well = look(&self.ctx, name, &raw, &s, self.away, out));
                            if well.is_ok() {
                                self.stop.wait(10); // reports come every second; this is often enough
                            }
                        }
                    }
                    if let Err(e) = well {
                        self.tell(|out| out.wrong("filament.unfollowed", name, &e));
                        eprintln!("spool tracking for {name}: {e:?}");
                    } else if !self.stop.on() {
                        self.tell(|out| {
                            out.say("printer.lost", name, json!({}));
                            self.gone(name, out);
                        });
                    }
                }
            }
            self.stop.wait(wait);
            wait = (wait * 2).min(600);
        }
    }

    fn run(self: Arc<Self>) {
        let mut threads: HashMap<String, JoinHandle<()>> = HashMap::new();
        while !self.stop.on() {
            let names = Printers::of(&self.ctx).call("list_printers", &Obj::new());
            if let Some(Err(e)) = &names {
                eprintln!("the saved printers can't be read: {e:?}");
            }
            let names = names.and_then(Result::ok).unwrap_or_default();
            let names: HashSet<String> = list(&names).map(|p| text(&p["name"])).collect();
            for name in names {
                if threads.get(&name).is_none_or(JoinHandle::is_finished) {
                    let (me, who) = (self.clone(), name.clone());
                    threads.insert(name, thread::spawn(move || me.follow(&who)));
                }
            }
            self.stop.wait(15);
        }
    }
}

/// Starts following every saved printer, the first time it is called with this `id`. Then waits up to a second for lines for the
/// activity log, and gives them back.
pub fn watch(ctx: &Ctx, id: &str, away: f64) -> Value {
    let w = {
        let mut all = hold(&WATCHES);
        all.entry(id.into())
            .or_insert_with(|| {
                let w = Arc::new(Watch {
                    ctx: ctx.clone(),
                    away,
                    stop: Stop::default(),
                    lines: Mutex::default(),
                    news: Condvar::new(),
                });
                let me = w.clone();
                thread::spawn(move || me.run());
                w
            })
            .clone()
    };
    let lines = hold(&w.lines);
    let waited = w
        .news
        .wait_timeout_while(lines, Duration::from_secs(1), |l| l.is_empty());
    let (mut lines, _) = waited.unwrap_or_else(PoisonError::into_inner);
    std::mem::take(&mut *lines).into()
}

pub fn unwatch(id: &str) {
    if let Some(w) = hold(&WATCHES).remove(id) {
        w.stop.set();
    }
}
