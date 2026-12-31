//! What Rust has to say to the activity log (`harness/studio3d/journal.py`). The log is written there; this only holds the lines until they
//! are fetched, right after each call.

use crate::Fail;
use serde_json::Value;
use std::sync::{Mutex, PoisonError};

/// More than this at once is a flood; the log would drop them too.
const MOST: usize = 200;

/// A line: its code, the printer it is about, the kind of error, and more facts as JSON. Never the error's own words, which could
/// name someone.
pub type Line = (String, String, &'static str, String);

static LINES: Mutex<Vec<Line>> = Mutex::new(vec![]);

pub fn note(code: &str, printer: &str, why: &Fail) {
    put((code.into(), printer.into(), kind(why), "{}".into()));
}

/// One with facts, such as how long it took. `error` in them is the name of its kind.
pub fn line(code: &str, facts: &Value) {
    put((code.into(), String::new(), "", facts.to_string()));
}

fn put(line: Line) {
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
