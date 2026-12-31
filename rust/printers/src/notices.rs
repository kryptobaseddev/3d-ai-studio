//! What a printer's reports mean for the people who want to hear about it: twin of `step`, `news` and `more` in
//! harness/studio3d/notices.py. Each takes what was known before and gives back what is known now, and what to tell.

use serde_json::{Value, json};
use studio3d_spools::py::{Obj, at, float, or_text, round, text, truthy};

pub const BUSY: [&str; 4] = ["PREPARE", "SLICING", "RUNNING", "PAUSE"];
const STATES: [&str; 7] = ["IDLE", "PREPARE", "SLICING", "RUNNING", "PAUSE", "FINISH", "FAILED"];
/// "Printing was cancelled": someone did that on purpose, and knows
pub const CANCELED: [&str; 2] = ["0300-400C", "0500-400E"];
/// a slot that doesn't feed pauses the print, and the printer often goes on by itself within a minute
const PAUSED: f64 = 120.0;
/// why a print stopped can come just after the word that it did
const SETTLE: f64 = 8.0;
/// what was told is over when it has been over for this long
const AGAIN: f64 = 3600.0;
const PERCENT: [i64; 4] = [25, 50, 75, 90];
const MINUTES: [i64; 3] = [60, 30, 10];
const HUMID: [i64; 3] = [40, 50, 60];
/// low from the first number down, fine again from the second up: percent, or grams
const LOW: [f64; 2] = [10.0, 20.0];
const LOW_G: [f64; 2] = [150.0, 200.0];

/// Has the printer said how it is? Right after connecting it hasn't.
pub fn has_said(s: &Value) -> bool {
    s["state"].as_str().is_some_and(|s| STATES.contains(&s))
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn cut(s: &str, most: usize) -> String {
    s.chars().take(most).collect()
}

fn words(problem: &Value) -> Value {
    let help = or_text(&problem["help"]);
    if help.starts_with("http") {
        Value::Null
    } else {
        cut(&help, 300).into()
    }
}

fn notice(kind: &str, s: &Value) -> Value {
    let why = if kind == "finished" {
        None
    } else {
        list(&s["problems"]).next()
    };
    let job = &s["job"];
    let title = if truthy(job) { text(job) } else { "A print".into() };
    json!({"kind": kind, "title": cut(&title, 200), "why": why.map(words)})
}

/// The end of a print: [what is known now, a notice or null]. A printer keeps saying FINISH until its next print, so an end counts
/// only after a print was seen, or when its name is not the one we knew.
pub fn step(was: &Value, s: &Value, now: f64) -> Value {
    let (state, job) = (or_text(&s["state"]), &s["job"]);
    let new = || json!({"job": job, "over": false});
    if BUSY.contains(&state.as_str()) {
        let fresh = !truthy(was) || truthy(&was["over"]) || was["job"] != *job;
        let was = if fresh { &new() } else { was };
        if state != "PAUSE" || !list(&s["problems"]).any(|p| p["level"] == "print error") {
            return json!([new(), null]); // paused by a person
        }
        let since = was["paused"].as_f64().unwrap_or(now);
        let told = truthy(&was["told"]);
        let tell = now - since >= PAUSED && !told;
        let known = json!({"job": job, "over": false, "paused": since, "told": tell || told});
        return json!([known, tell.then(|| notice("paused", s))]);
    }
    if !["FINISH", "FAILED", "IDLE"].contains(&state.as_str()) {
        return json!([was, null]); // it has not said yet
    }
    let mut over = json!({"job": job, "over": true});
    let ending = was.get("ending");
    if state == "IDLE" || !truthy(was) || (truthy(&was["over"]) && was["job"] == *job && ending.is_none()) {
        return json!([over, null]); // nothing new. After IDLE nobody can tell how it ended
    }
    if state == "FINISH" {
        return json!([over, notice("finished", s)]);
    }
    if list(&s["problems"]).any(canceled) {
        return json!([over, null]);
    }
    let since = ending.and_then(Value::as_f64).unwrap_or(now);
    if now - since < SETTLE {
        over["ending"] = since.into();
        return json!([over, null]);
    }
    json!([over, notice("stopped", s)])
}

fn canceled(p: &Value) -> bool {
    p["code"].as_str().is_some_and(|c| CANCELED.contains(&c))
}

/// What a step means for the activity log: also a start and a cancel, which no phone hears about.
pub fn news(was: &Value, known: &Value, notice: &Value, s: &Value) -> Value {
    if !truthy(known) {
        return Value::Null;
    }
    let had = truthy(was);
    let (over, other) = (truthy(&was["over"]), was["job"] != known["job"]);
    let ending = was.get("ending").is_some();
    if !truthy(&known["over"]) {
        return if !had || over || other {
            "prints.started".into()
        } else {
            Value::Null
        };
    }
    if truthy(notice) {
        return format!("prints.{}", text(&notice["kind"])).into();
    }
    if s["state"] == "IDLE" {
        // its end came and went while nobody looked
        return if had && (!over || ending) {
            "prints.ended".into()
        } else {
            Value::Null
        };
    }
    let seen = had && (!over || other || ending);
    if seen && known.get("ending").is_none() && s["state"] == "FAILED" {
        "prints.canceled".into()
    } else {
        Value::Null
    }
}

/// True the one time this has been so for `hold` seconds. None when nobody can tell, or it is just beside the limit.
fn once(marks: &mut Obj, key: &str, on: Option<bool>, now: f64, hold: f64) -> bool {
    let mark = marks.get(key).cloned();
    match (on, mark) {
        (Some(true), mark) => {
            let mark = mark.filter(truthy).unwrap_or_else(|| json!({"since": now}));
            let told = truthy(&mark["told"]);
            let tell = !told && now - mark["since"].as_f64().unwrap_or(now) >= hold;
            marks.insert(key.into(), if tell || told { json!({"told": true}) } else { mark });
            tell
        }
        (Some(false), Some(mark)) => {
            let gone = mark["gone"].as_f64().unwrap_or(now);
            if truthy(&mark["told"]) && now - gone < AGAIN {
                marks.insert(key.into(), json!({"told": true, "gone": gone}));
            } else {
                marks.shift_remove(key);
            }
            false
        }
        _ => false,
    }
}

/// The limits this reading has just passed. One counts only after the print was seen on its other side.
fn passed(p: &mut Value, what: &str, limits: &[i64], value: Option<f64>, up: bool) -> Vec<i64> {
    let Some(value) = value else { return vec![] };
    let done_key = format!("{what}_done");
    let numbers = |v: &Value| list(v).filter_map(Value::as_i64).collect::<Vec<_>>();
    let (ahead, mut done) = (numbers(&p[what]), numbers(&p[&done_key]));
    let over = |n: &i64| if up { value >= *n as f64 } else { value <= *n as f64 };
    let new: Vec<i64> = limits
        .iter()
        .copied()
        .filter(|n| over(n) && ahead.contains(n))
        .collect();
    let left = |n: &i64| !over(n) && !done.contains(n) || ahead.contains(n) && !new.contains(n);
    p[what] = limits.iter().copied().filter(left).collect();
    done.extend(&new);
    p[done_key] = done.into();
    new
}

struct Told(Vec<Value>);

impl Told {
    fn tell(&mut self, kind: &str, title: &Value, also: Value) {
        let title = if title.is_null() { "A print".into() } else { text(title) };
        let mut n = json!({"kind": kind, "title": cut(&title, 200), "why": null});
        for (k, v) in also.as_object().into_iter().flatten() {
            n[k] = v.clone();
        }
        self.0.push(n);
    }
}

/// Every other kind: [what is known now, notices]. `s` is null while the printer can't be reached. A value it doesn't give keeps its
/// kinds silent. A print that was already going at the first look is not told as started.
pub fn more(was: &Value, s: &Value, now: f64, away: f64) -> Value {
    let first = was.is_null();
    let own = |k: &str| was[k].as_object().cloned().unwrap_or_default();
    let (mut marks, mut dry, mut ended) = (own("marks"), own("dry"), was["ended"].clone());
    let mut print = if truthy(&was["print"]) {
        was["print"].clone()
    } else {
        Value::Null
    };
    let mut out = Told(vec![]);
    let known = |print: Value, ended: Value, marks: Obj, dry: Obj| json!({"print": print, "ended": ended, "marks": marks, "dry": dry});
    if s.is_null() {
        if !print.is_null() && once(&mut marks, "lost", Some(true), now, away) {
            out.tell("lost", &print["job"], Value::Null);
        }
        return if first {
            json!([null, out.0])
        } else {
            json!([known(print, ended, marks, dry), out.0])
        };
    }
    let state = or_text(&s["state"]);
    if !STATES.contains(&state.as_str()) {
        return json!([was, []]); // it has not said yet
    }
    once(&mut marks, "lost", Some(false), now, 0.0);
    if BUSY.contains(&state.as_str()) {
        follow(&mut print, s, &state, first, &mut out);
    } else if !print.is_null() {
        (print, ended) = (Value::Null, now.into());
        marks.shift_remove("lost");
    }
    let mut here: Vec<String> = vec![];
    // one that comes with a print, or with its end, is told as that
    let with_print = !print.is_null() || ended.as_f64().is_some_and(|e| now - e < 300.0);
    let mut bad = None;
    for x in list(&s["problems"]).filter(|x| x["level"] == "fatal" || x["level"] == "serious") {
        let key = format!("problem {}", text(&x["code"]));
        here.push(key.clone());
        if with_print {
            marks.insert(key, json!({"told": true})); // and stays so until the print is over, however often it comes and goes
        } else if once(&mut marks, &key, Some(true), now, 30.0) {
            bad = bad.or(Some(x));
        }
    }
    if let Some(x) = bad {
        out.tell("problem", &json!(""), json!({"why": words(x)}));
    }
    for f in list(&s["filaments"]).filter(|f| truthy(&f["loaded"])) {
        low(f, &mut marks, &mut here, now, &mut out);
    }
    for u in list(&s["filament_units"]) {
        air(u, &mut marks, &mut dry, &mut here, now, &mut out);
    }
    let old: Vec<String> = marks.keys().cloned().collect();
    for key in old {
        if key != "lost" && !here.contains(&key) && !(with_print && key.starts_with("problem ")) {
            once(&mut marks, &key, Some(false), now, 0.0);
        }
    }
    json!([known(print, ended, marks, dry), out.0])
}

/// How a print goes on.
fn follow(print: &mut Value, s: &Value, state: &str, first: bool, out: &mut Told) {
    let job = &s["job"];
    let (layer, percent, left) = (
        float(&s["layer"]),
        float(&s["progress_percent"]),
        float(&s["minutes_left"]),
    );
    let far = print["far"].as_f64().unwrap_or(0.0);
    let other = print["job"] != *job;
    // one that ran and now gets ready, or is back at its beginning, is another print, also when nobody saw the end and the name is the
    // same. Another name alone is not: it was renamed
    let ran = truthy(&print["ran"]);
    let back = ran
        && (state == "PREPARE"
            || state == "SLICING"
            || percent.is_some_and(|p| p + 10.0 <= far)
            || other && print["layer"] == "over" && layer.is_some_and(|l| l <= 1.0));
    if print.is_null() || back || other && !ran {
        *print = json!({"job": job, "started": first});
    }
    print["job"] = job.clone();
    if state != "RUNNING" {
        return; // before that it still says things about the last print
    }
    print["ran"] = true.into();
    if let Some(p) = percent {
        let far = print["far"].as_f64().unwrap_or(0.0);
        print["far"] = whole(far.max((p / 5.0).floor() * 5.0));
    }
    // well under way when first seen: too late to say so. It may also be what is left of the last print, and then it starts from the
    // beginning soon
    if !truthy(&print["started"]) && percent.unwrap_or(0.0) < 5.0 && layer.unwrap_or(0.0) <= 1.0 {
        print["started"] = true.into();
        out.tell("started", job, Value::Null);
    }
    match layer {
        Some(l) if l <= 1.0 && !truthy(&print["layer"]) => print["layer"] = "first".into(),
        Some(l) if l > 1.0 && print["layer"] == "first" => {
            print["layer"] = "over".into();
            out.tell("layer", job, Value::Null);
        }
        _ => {}
    }
    let new = passed(print, "percent", &PERCENT, percent, true);
    if !new.is_empty() && percent.is_some_and(|p| p < 100.0) {
        out.tell("percent", job, json!({"passed": new, "value": s["progress_percent"]}));
    }
    let new = passed(print, "minutes", &MINUTES, left.filter(|m| *m != 0.0), false);
    if !new.is_empty() {
        out.tell("minutes", job, json!({"passed": new, "value": s["minutes_left"]}));
    }
}

/// 25.0 as 25
fn whole(v: f64) -> Value {
    if v.fract() == 0.0 { json!(v as i64) } else { json!(v) }
}

/// Filament that runs out.
fn low(f: &Value, marks: &mut Obj, here: &mut Vec<String>, now: f64, out: &mut Told) {
    let (percent, grams) = (float(&f["remaining_percent"]), float(&f["left_g"]));
    // a sudden 0 percent is "not measured"
    let (left, limits) = if percent.is_some() {
        (percent.filter(|p| *p != 0.0), LOW)
    } else {
        (grams, LOW_G)
    };
    let on = match left {
        Some(l) if l <= limits[0] => Some(true),
        Some(l) if l >= limits[1] => Some(false),
        _ => None,
    };
    let what = if truthy(&f["spool"]) {
        &f["spool"]
    } else {
        &f["material"]
    };
    let key = format!(
        "low {}:{} {} {}",
        text(&f["unit"]),
        text(&f["slot"]),
        text(what),
        text(&f["color"])
    );
    here.push(key.clone());
    if once(marks, &key, on, now, 0.0) {
        let name = [&f["name"], &f["material"]]
            .into_iter()
            .find(|v| truthy(v))
            .map_or("filament".into(), text);
        let much = match percent {
            Some(_) => format!("{}%", text(&f["remaining_percent"])),
            None => format!("about {} g", round(grams.unwrap_or(0.0), 0) as i64),
        };
        out.tell(
            "low",
            &format!("{}, {name}, {much} left", text(&f["label"])).into(),
            Value::Null,
        );
    }
}

/// How damp it is in a unit, and whether its drying is done.
fn air(u: &Value, marks: &mut Obj, dry: &mut Obj, here: &mut Vec<String>, now: f64, out: &mut Told) {
    for (n, z) in list(&u["zones"]).enumerate() {
        let id = format!("{}:{n}", text(&u["unit"]));
        let (damp, left) = (float(&z["humidity_percent"]), float(&z["drying_minutes_left"]));
        let slots: Vec<String> = list(&z["slots"]).map(text).collect();
        let place = if slots.is_empty() {
            text(&u["name"])
        } else {
            format!("slots {}", slots.join(" and "))
        };
        let drying = left.is_some_and(|l| l != 0.0);
        let mut new = vec![];
        for x in HUMID {
            // drying drives the water out of the filament and into the air
            let on = match damp {
                _ if drying => None,
                Some(h) if h >= x as f64 => Some(true),
                Some(h) if h <= (x - 5) as f64 => Some(false),
                _ => None,
            };
            let key = format!("damp {id} {x}");
            here.push(key.clone());
            if once(marks, &key, on, now, 600.0) {
                new.push(x);
            }
        }
        if !new.is_empty() {
            out.tell(
                "humidity",
                &format!("{}% in {place}", text(&z["humidity_percent"])).into(),
                json!({"passed": new}),
            );
        }
        if let Some(left) = left.filter(|l| *l != 0.0) {
            let end = now + left * 60.0;
            if (at(dry, &id).as_f64().unwrap_or(0.0) - end).abs() > 300.0 {
                dry.insert(id, end.into());
            }
        } else if left.is_some()
            && let Some(end) = dry.shift_remove(&id).and_then(|v| v.as_f64())
            && now >= end - 600.0
        {
            out.tell("dried", &place.into(), Value::Null); // else someone stopped it
        }
    }
}
