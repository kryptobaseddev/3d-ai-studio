//! What a tool that is at work shares with whoever asked for it: what happens, what the person may do, and whether to stop. And the
//! turns: one thing at a time changes a model, and one job at a time is made ready.

use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, VecDeque},
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use studio3d_spools::{Fail, Res, py::round};

pub fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

// ---- turns

static TAKEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
static FREED: Condvar = Condvar::new();

/// The turn for slicing and making designs, for the whole app. Python's own `Workspace.lock` takes this one too.
pub const WORK: &str = "work";

/// Takes the turn of this name, waiting at most so many seconds. Whoever takes it gives it back with `free`.
pub fn take(name: &str, seconds: f64) -> bool {
    let end = Instant::now() + Duration::from_secs_f64(seconds.clamp(0.0, 1e6));
    let mut taken = hold(&TAKEN);
    while taken.contains(name) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        taken = FREED
            .wait_timeout(taken, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    taken.insert(name.into());
    true
}

pub fn free(name: &str) {
    hold(&TAKEN).remove(name);
    FREED.notify_all();
}

pub fn busy(name: &str) -> bool {
    hold(&TAKEN).contains(name)
}

pub struct Turn(String);

impl Turn {
    pub fn of(name: impl Into<String>) -> Self {
        let name = name.into();
        while !take(&name, 3600.0) {}
        Self(name)
    }

    /// None when somebody else has it. (Not `then_some`: a turn made and thrown away would give back the other one.)
    pub fn now(name: impl Into<String>) -> Option<Self> {
        let name = name.into();
        take(&name, 0.0).then(|| Self(name))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        free(&self.0);
    }
}

// ---- the line

#[derive(Default)]
struct Now {
    news: VecDeque<Value>,
    rights: Vec<String>,
    /// an agent the person lets spend credits without asking each time
    spend: bool,
    stopped: bool,
    spent: Vec<String>,
    question: Option<Value>,
}

#[derive(Default)]
pub struct Line {
    /// in a chat a question waits for its answer; an agent is told to come back
    pub wait: bool,
    /// the tool call it belongs to, and where its cards are kept
    pub call: Option<(String, PathBuf)>,
    now: Mutex<Now>,
    ring: Condvar,
}

const NO: [(&str, &str); 8] = [
    ("admin", "only an admin can do that"),
    ("prints", "an admin hasn't given you the printers yet"),
    ("filament", "an admin hasn't let you change filament yet"),
    ("settings", "an admin hasn't let you change saved print settings yet"),
    ("share", "an admin hasn't let you share with others yet"),
    ("agents", "an admin hasn't let you connect agents yet"),
    ("chat", "an admin hasn't given you the chat yet"),
    ("credits", "an admin hasn't let you spend Meshy credits yet"),
];

impl Line {
    pub fn new(wait: bool, call: Option<(String, PathBuf)>) -> Self {
        Self {
            wait,
            call,
            ..Self::default()
        }
    }

    /// Something that happens. In a chat, what makes a card is kept, so the page can show it again after a reload.
    pub fn emit(&self, mut e: Value) {
        if let Some((call, log)) = &self.call {
            let call = if call.is_empty() { Value::Null } else { json!(call) }; // a person did it by hand
            let mut all = json!({"call": call, "at": round(now(), 1)});
            if let (Some(all), Some(e)) = (all.as_object_mut(), e.as_object()) {
                all.extend(e.clone());
            }
            e = all;
            if e["type"] != "working" {
                let put = || {
                    let mut f = OpenOptions::new().append(true).create(true).open(log)?;
                    f.write_all(format!("{e}\n").as_bytes())
                };
                if let Err(why) = put() {
                    eprintln!("a card was not kept: {why}");
                }
            }
        }
        self.last(e);
    }

    /// Passes it on without keeping it.
    pub fn last(&self, e: Value) {
        hold(&self.now).news.push_back(e);
        self.ring.notify_all();
    }

    /// The next thing that happened, or None when it stays quiet for so long.
    pub fn next(&self, seconds: f64) -> Option<Value> {
        let wait = Duration::from_secs_f64(seconds.clamp(0.0, 60.0));
        let now = hold(&self.now);
        let quiet = |n: &mut Now| n.news.is_empty();
        let (mut now, _) = self
            .ring
            .wait_timeout_while(now, wait, quiet)
            .unwrap_or_else(PoisonError::into_inner);
        now.news.pop_front()
    }

    /// What its person may do right now. Told again while it works, so what is taken away counts at once.
    pub fn may(&self, rights: &Value, spend: bool) {
        let mut now = hold(&self.now);
        let all = rights.as_array().into_iter().flatten();
        now.rights = all.filter_map(|r| r.as_str().map(String::from)).collect();
        now.spend = spend;
    }

    pub fn need(&self, right: &str) -> Res<()> {
        if hold(&self.now).rights.iter().any(|r| r == right) {
            return Ok(());
        }
        let why = NO
            .iter()
            .find(|(r, _)| *r == right)
            .map_or("that isn't allowed", |(_, w)| *w);
        Err(Fail::Denied(why.into()))
    }

    /// Counts what is spent without asking, if this one may.
    pub fn may_spend(&self, cost: &str) -> bool {
        let mut now = hold(&self.now);
        if now.spend {
            now.spent.push(cost.into());
        }
        now.spend
    }

    pub fn spent(&self) -> Vec<String> {
        hold(&self.now).spent.clone()
    }

    pub fn stop(&self) {
        hold(&self.now).stopped = true;
    }

    pub fn stopped(&self) -> bool {
        hold(&self.now).stopped
    }

    /// The question an agent has to come back for.
    pub fn ask(&self, q: Value) {
        hold(&self.now).question = Some(q);
    }

    pub fn question(&self) -> Option<Value> {
        hold(&self.now).question.take()
    }
}
