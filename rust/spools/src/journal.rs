//! What Rust has to say to the activity log (`harness/studio3d/journal.py`). The log is written there; this only holds the lines until they
//! are fetched, right after each call.

use crate::Fail;
use serde_json::Value;
use std::{
    cell::RefCell,
    sync::{Mutex, OnceLock, PoisonError},
};

/// More than this at once is a flood; the log would drop them too.
const MOST: usize = 200;

/// A line: its code, the printer it is about, the kind of error, and more facts as JSON. Never the error's own words, which could
/// name someone.
pub type Line = (String, String, &'static str, String);

static LINES: Mutex<Vec<Line>> = Mutex::new(vec![]);

/// Where lines go in the app's own program, with whose folder the work is for.
type Sink = fn(Line, Option<String>);
static SINK: OnceLock<Sink> = OnceLock::new();

/// From now on each line goes there at once.
pub fn sink(to: Sink) {
    SINK.set(to).ok();
}

thread_local! {
    static HOME: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Whose folder this thread works for.
pub fn home() -> Option<String> {
    HOME.with_borrow(Clone::clone)
}

/// A thread that carries on with somebody's work has to be told for whom.
pub fn work_for(home: Option<String>) {
    HOME.set(home);
}

pub fn note(code: &str, printer: &str, why: &Fail) {
    put((code.into(), printer.into(), kind(why), "{}".into()));
}

/// About a printer, with facts.
pub fn of_printer(code: &str, printer: &str, facts: &Value) {
    put((code.into(), printer.into(), "", facts.to_string()));
}

/// One with facts, such as how long it took. `error` in them is the name of its kind.
pub fn line(code: &str, facts: &Value) {
    put((code.into(), String::new(), "", facts.to_string()));
}

fn put(line: Line) {
    if let Some(sink) = SINK.get() {
        return sink(line, home());
    }
    let mut lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    if lines.len() < MOST {
        lines.push(line);
    }
}

/// All of them, once.
pub fn take() -> Vec<Line> {
    std::mem::take(&mut LINES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The names `harness/studio3d/rust.py` knows the errors by.
pub fn kind(why: &Fail) -> &'static str {
    match why {
        Fail::Value(_) => "value",
        Fail::Missing(_) => "missing",
        Fail::NoFile(_) => "no file",
        Fail::Runtime(_) => "runtime",
        Fail::Printer(_) => "printer",
        Fail::Denied(_) => "denied",
        Fail::Broken(_) => "broken",
    }
}
