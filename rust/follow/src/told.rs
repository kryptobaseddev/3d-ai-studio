//! The notices that still have to be sent, and what is known about each printer: twin of the lower half of
//! harness/studio3d/notices.py. All of it is in one file, so a restart neither loses a notice nor sends one twice.

use crate::now;
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Mutex, MutexGuard, PoisonError},
};
use studio3d_printers::{notices, saved::Printers};
use studio3d_spools::{
    Ctx, Fail, Res, keep,
    py::{Obj, at, float, text, truthy},
};

const FILE: &str = "notices.json";
/// An older version refuses a list with a kind it doesn't know, so only these are in "waiting", and the others in "waiting_more".
const FIRST: [&str; 3] = ["finished", "stopped", "paused"];
const OF_PRINT: [&str; 8] = [
    "finished", "stopped", "paused", "started", "layer", "percent", "minutes", "lost",
];
/// an older notice is no news
const KEPT: f64 = 12.0 * 3600.0;

static TURN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn cut(s: &str) -> String {
    s.chars().take(200).collect()
}

fn num(v: &Value) -> f64 {
    float(v).unwrap_or(0.0)
}

pub struct Kept {
    printers: Obj,
    more: Obj,
    started: Obj,
    app: Obj,
    asked: Obj,
    /// one list for everything here; `write` takes it apart
    waiting: Vec<Value>,
}

impl Kept {
    /// A file that is missing or damaged holds nothing.
    fn read(ctx: &Ctx) -> Self {
        let d: Obj = fs::read(ctx.config.join(FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let dict = |k| at(&d, k).as_object().cloned().unwrap_or_default();
        let lists = ["waiting", "waiting_more"].map(|k| at(&d, k).as_array().cloned().unwrap_or_default());
        let mut waiting = lists.concat();
        waiting.sort_by(|a, b| num(&a["at"]).total_cmp(&num(&b["at"])));
        Self {
            printers: dict("printers"),
            more: dict("more"),
            started: dict("started"),
            app: dict("app"),
            asked: dict("asked"),
            waiting,
        }
    }

    fn write(self, ctx: &Ctx) -> Res<()> {
        let now = now();
        let (first, more): (Vec<_>, Vec<_>) = self
            .waiting
            .into_iter()
            .filter(|n| now - num(&n["at"]) < KEPT)
            .partition(|n| n["kind"].as_str().is_some_and(|k| FIRST.contains(&k)));
        let d = json!({"printers": self.printers, "more": self.more, "started": self.started, "app": self.app,
                       "asked": self.asked, "waiting": first, "waiting_more": more});
        keep::write(&ctx.config.join(FILE), d.to_string(), keep::PRIVATE).map_err(|e| Fail::Broken(e.to_string()))
    }

    fn add(&mut self, n: Value) {
        let id = uuid::Uuid::new_v4().simple().to_string()[16..].to_string();
        let mut all =
            json!({"id": id, "at": now(), "printer": null, "title": "", "why": null, "home": null, "job": null});
        if let (Some(all), Value::Object(n)) = (all.as_object_mut(), n) {
            all.extend(n);
        }
        self.waiting.push(all);
    }

    fn of_printer(&mut self, printer: &str, notice: &Value, now: f64) {
        let who = at(&self.started, printer);
        // else it was started elsewhere, and is anyone's
        let mine = notice["kind"].as_str().is_some_and(|k| OF_PRINT.contains(&k)) && who["title"] == notice["title"];
        let theirs = |k: &str| if mine { who[k].clone() } else { Value::Null };
        let mut n = json!({"at": now, "printer": printer});
        if let (Some(n), Some(more)) = (n.as_object_mut(), notice.as_object()) {
            n.extend(more.clone());
            n.insert("home".into(), theirs("home"));
            n.insert("job".into(), theirs("job"));
        }
        self.add(n);
    }

    /// Leaves out what `gone` says. Was there any?
    fn drop(&mut self, gone: impl Fn(&Value) -> bool) -> bool {
        let had = self.waiting.len();
        self.waiting.retain(|n| !gone(n));
        self.waiting.len() < had
    }

    /// The questions that a person still has to answer, as far as we can tell.
    fn still_asked(&mut self, ctx: &Ctx) {
        self.asked.retain(|_, q| open(ctx, q) != Some(false));
    }
}

/// Changes what is kept. `how` says whether there is anything to write.
fn change(ctx: &Ctx, how: impl FnOnce(&mut Kept) -> bool) -> Res<()> {
    let _turn = turn();
    let mut d = Kept::read(ctx);
    if how(&mut d) { d.write(ctx) } else { Ok(()) }
}

fn lost(printer: &str) -> impl Fn(&Value) -> bool {
    move |n| n["kind"] == "lost" && n["printer"] == printer
}

/// Does it still wait for a yes? None when nobody can tell now.
fn open(ctx: &Ctx, still: &Value) -> Option<bool> {
    let ask = |a: Value| a.as_object().cloned().unwrap_or_default();
    if let Some(folder) = still.get("folder") {
        let now = Printers::of(ctx)
            .call("waiting", &ask(json!({"job_dir": folder})))?
            .ok()?;
        return Some(!still["ticket"].is_null() && now["ticket"] == still["ticket"]);
    }
    let a = ask(json!({"root": still.get("root")?, "aid": still.get("ask")?}));
    Some(studio3d_maker::call(ctx, "asks.state", &a)?.ok()? == "waiting")
}

/// What a printer says about its print. Gives back what is new for the activity log, or null.
pub fn look(ctx: &Ctx, printer: &str, s: &Value, now: f64) -> Res {
    let mut new = Value::Null;
    change(ctx, |d| {
        let was = at(&d.printers, printer).clone();
        let step = notices::step(&was, s, now);
        let (known, notice) = (&step[0], &step[1]);
        if *known == was && notice.is_null() {
            return false;
        }
        d.printers.insert(printer.into(), known.clone());
        if !notice.is_null() {
            d.of_printer(printer, notice, now);
        }
        new = notices::news(&was, known, notice, s);
        true
    })?;
    Ok(new)
}

/// Everything `look` doesn't tell. `s` is null while the printer can't be reached, and that is news after `away` seconds.
pub fn also(ctx: &Ctx, printer: &str, s: &Value, now: f64, away: f64) -> Res<()> {
    change(ctx, |d| {
        let was = at(&d.more, printer).clone();
        let mut r = notices::more(&was, s, now, away);
        let (mut known, told) = (r[0].take(), r[1].take());
        let mut same = known == was;
        if notices::has_said(s) && d.drop(lost(printer)) {
            // it is back before anyone was told
            if let Some(m) = known["marks"].as_object_mut() {
                m.shift_remove("lost");
            }
            same = false;
        }
        let told = told.as_array().map_or(&[][..], |t| t);
        if same && told.is_empty() {
            return false;
        }
        d.more.insert(printer.into(), known);
        told.iter().for_each(|n| d.of_printer(printer, n, now));
        true
    })
}

/// The app has started. How long a printer was out of reach before that says nothing: nobody was looking since.
fn begin(d: &mut Kept) {
    for k in d.more.values_mut() {
        if let Some(m) = k["marks"].as_object_mut()
            && m.get("lost").is_none_or(|l| !truthy(&l["told"]))
        {
            m.shift_remove("lost");
        }
    }
}

fn asks(ctx: &Ctx, d: &mut Kept, a: &Obj) -> Res<()> {
    let get = |k| at(a, k);
    let title = match get("job") {
        j if truthy(j) => {
            let job = Obj::from_iter([("job_dir".into(), get("still")["folder"].clone())]);
            let about = studio3d_prints::call(&ctx.data, "about.read", &job)
                .unwrap_or_else(|| Err(Fail::Broken("about.read is gone".into())))?;
            cut(&text(&about["name"]))
        }
        _ => String::new(),
    };
    d.add(
        json!({"kind": "yes", "title": title, "printer": get("printer"), "home": get("home"), "job": get("job"), "chat": get("chat"),
               "ask": get("ask"), "paid": get("paid"), "still": get("still"), "after": now() + num(get("looking"))}),
    );
    if let Some(chat) = get("chat").as_str().filter(|c| !c.is_empty()) {
        d.still_asked(ctx);
        d.asked.insert(chat.into(), get("still").clone());
    }
    Ok(())
}

/// This person has it on screen: "job:...", "chat:..." or "ask:...".
fn seen(d: &mut Kept, home: &Value, what: &str) -> bool {
    let (key, it) = what.split_once(':').unwrap_or((what, ""));
    ["job", "chat", "ask"].contains(&key) && d.drop(|n| n.get("after").is_some() && n["home"] == *home && n[key] == it)
}

/// What has not been sent yet, oldest first.
fn waiting(ctx: &Ctx) -> Res {
    let now = now();
    let mut left = vec![];
    change(ctx, |d| {
        let due = |n: &Value| num(&n["after"]) <= now;
        let had = d.waiting.len();
        for n in std::mem::take(&mut d.waiting) {
            let still = if truthy(&n["still"]) && due(&n) {
                open(ctx, &n["still"])
            } else {
                Some(true)
            };
            if now - num(&n["at"]) >= KEPT || still == Some(false) {
                continue;
            }
            if due(&n) && still == Some(true) {
                let mut n = n.clone();
                if let Some(n) = n.as_object_mut() {
                    n.shift_remove("still");
                    n.shift_remove("after");
                }
                left.push(n);
            }
            d.waiting.push(n);
        }
        d.waiting.len() < had
    })?;
    Ok(left.into())
}

/// By the names in notices.py. None when it is not one of these.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let get = |k| at(a, k);
    let done = |r: Res<()>| r.map(|()| Value::Null);
    let printer = text(get("printer"));
    let home = get("home");
    Some(match name {
        "look" => look(ctx, &printer, get("s"), num(get("now"))),
        "_also" => done(also(ctx, &printer, get("s"), num(get("now")), num(get("away")))),
        "started" => done(change(ctx, |d| {
            let who = json!({"title": cut(&text(get("title"))), "home": home, "job": get("job")});
            d.started.insert(printer, who);
            true
        })),
        "begin" => {
            crate::follow::again(ctx);
            done(change(ctx, |d| {
                begin(d);
                true
            }))
        }
        "removed" => done(change(ctx, |d| {
            for k in [&mut d.printers, &mut d.more, &mut d.started] {
                k.shift_remove(&printer);
            }
            d.drop(lost(&printer));
            true
        })),
        "app" => done(change(ctx, |d| {
            let (kind, what) = (text(get("kind")), get("what"));
            if at(&d.app, &kind) == what {
                return false;
            }
            d.app.insert(kind.clone(), what.clone());
            if truthy(what) {
                d.add(json!({"kind": kind}));
            } else {
                d.drop(|n| n["kind"] == kind.as_str());
            }
            true
        })),
        "put" => done(change(ctx, |d| {
            d.add(get("notice").clone());
            true
        })),
        "asks" => {
            let mut r = Ok(());
            done(
                change(ctx, |d| {
                    r = asks(ctx, d, a);
                    r.is_ok()
                })
                .and(r),
            )
        }
        "asking" => {
            let _turn = turn();
            let d = Kept::read(ctx);
            let still = at(&d.asked, &text(get("chat")));
            Ok(json!(truthy(still) && open(ctx, still) != Some(false)))
        }
        "seen" => done(change(ctx, |d| seen(d, home, &text(get("what"))))),
        "forget" => done(change(ctx, |d| {
            d.drop(|n| n["home"] == *home);
            d.still_asked(ctx);
            d.started.retain(|_, v| v["home"] != *home);
            true
        })),
        "waiting" => waiting(ctx),
        "sent" => done(change(ctx, |d| {
            let ids = get("ids").as_array().cloned().unwrap_or_default();
            d.drop(|n| ids.contains(&n["id"]));
            true
        })),
        _ => return None,
    })
}
