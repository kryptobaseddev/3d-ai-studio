//! Tests hinges, snaps and latches before they are printed. Three ways in, all of them plain sums on this computer:
//! `sizes` from the sizes alone, `swing` turns one part around another, `bend` bends the real outline of a latch.
//!
//! The numbers for plastic come from printed test bars (plastics.rs). Nobody has compared the answers with real hinges yet, so every
//! answer says it is an estimate. docs/JOINTS.md

mod bend;
mod flat;
mod life;
mod plastics;
mod sizes;
mod slice;
mod swing;

pub use bend::bend;
pub use sizes::sizes;
pub use swing::{pick, swing, swing_in};

use life::Life;
use plastics::Plastic;
use serde_json::{Value, json};
use studio3d_spools::py::{Obj, at, round};

pub type Said<T> = Result<T, String>;

/// Pretend prints in a full test, and while looking for a better size.
const PRINTS: usize = 2000;
const TRY: usize = 300;
/// This many of 100 must be good.
const ENOUGH: f64 = 95.0;
/// Five times a day for over five years.
const OFTEN: f64 = 10_000.0;
const ESTIMATE: &str = "An estimate from tests of printed bars, not from printed hinges or latches. Print a small test piece of the joint before a big print.";

fn number(a: &Obj, k: &str, usual: f64, least: f64, most: f64) -> Said<f64> {
    let v = match at(a, k) {
        Value::Null => return Ok(usual),
        v => v.as_f64().ok_or_else(|| format!("{k} must be a number"))?,
    };
    if (least..=most).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{k} must be from {least} to {most}"))
    }
}

fn needed(a: &Obj, k: &str, least: f64, most: f64) -> Said<f64> {
    if at(a, k).is_null() {
        return Err(format!("{k} is missing"));
    }
    number(a, k, 0.0, least, most)
}

fn word<'a>(a: &'a Obj, k: &str, usual: &'a str) -> &'a str {
    at(a, k).as_str().filter(|s| !s.is_empty()).unwrap_or(usual)
}

fn often(a: &Obj) -> Said<usize> {
    Ok(number(a, "openings", OFTEN, 1.0, 100_000.0)? as usize)
}

/// What came out of it, in the order people read it.
#[derive(Default)]
struct Report {
    bad: Vec<String>,
    watch: Vec<String>,
    fixes: Vec<Value>,
    notes: Vec<String>,
    sources: Vec<&'static str>,
}

impl Report {
    fn of(p: &Plastic, borrowed: Option<&str>) -> Self {
        let mut r = Self::default();
        r.sources.push(p.source);
        r.notes.extend(borrowed.map(String::from));
        r
    }

    fn fix(&mut self, what: &str, to: f64, say: &str) {
        self.fixes.push(json!({"change": what, "to": round(to, 2), "say": say}));
    }

    fn done(mut self, what: &str, facts: Value) -> Value {
        let verdict = match (self.bad.is_empty(), self.watch.is_empty()) {
            (false, _) => "fails",
            (_, false) => "risky",
            _ => "good",
        };
        self.notes.push(ESTIMATE.into());
        self.sources.sort_unstable();
        self.sources.dedup();
        json!({"test": what, "verdict": verdict, "problems": self.bad, "watch": self.watch, "fixes": self.fixes,
               "facts": facts, "notes": self.notes, "sources": self.sources})
    }
}

/// A count people can read: 12,345 becomes 12,000.
fn about(n: f64) -> Value {
    if n >= 1e6 {
        return json!("over a million");
    }
    let tens = 10f64.powf((n.max(1.0).log10().floor() - 1.0).max(0.0));
    json!(((n / tens).round() * tens) as u64)
}

fn lived(l: &Life, often: usize) -> Value {
    json!({"openings": often, "test_prints": l.prints, "still_good_percent": round(l.good, 1), "half_fail_by": about(l.half),
           "first_5_percent_fail_by": about(l.first), "cracked": l.cracked, "broke_at_once": l.broke, "too_loose": l.loose,
           "hold_left_percent": round(l.hold * 100.0, 0)})
}

/// Says what the openings did to it.
fn judge(r: &mut Report, l: &Life, often: usize, what: &str) {
    if l.good < ENOUGH {
        let n = l.prints as f64 / 100.0;
        let (why, k) = [
            ("breaks the first time it is bent", l.broke),
            ("cracks where it bends", l.cracked),
            ("no longer holds", l.loose),
        ]
        .into_iter()
        .max_by_key(|x| x.1)
        .unwrap_or_default();
        let said = format!(
            "The {what} {why} in {:.0} of 100 prints within {often} openings.",
            k as f64 / n
        );
        if l.good < 80.0 { &mut r.bad } else { &mut r.watch }.push(said);
    }
}

/// The value nearest to `from` on the way to `to` where it is good.
fn nearest(from: f64, to: f64, good: impl Fn(f64) -> bool) -> Option<f64> {
    if !good(to) {
        return None;
    }
    let (mut bad, mut ok) = (from, to);
    for _ in 0..12 {
        let mid = f64::midpoint(bad, ok);
        if good(mid) { ok = mid } else { bad = mid }
    }
    Some(ok)
}

#[cfg(test)]
mod tests;
