//! What Rust has to say to the activity log (`harness/studio3d/journal.py`). The log is written there; this only holds the lines until they
//! are fetched, right after each call.

use crate::Fail;
use std::sync::{Mutex, PoisonError};

/// More than this at once is a flood; the log would drop them too.
const MOST: usize = 200;

/// A line: its code, the printer it is about, and the kind of error. Never the error's own words, which could name someone.
pub type Line = (&'static str, String, &'static str);

static LINES: Mutex<Vec<Line>> = Mutex::new(vec![]);

pub fn note(code: &'static str, printer: &str, why: &Fail) {
    let mut lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    if lines.len() < MOST {
        lines.push((code, printer.into(), kind(why)));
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
