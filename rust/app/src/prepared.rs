//! Reports an agent prepared, which wait for their person. docs/APP.md, "Reports and ideas".
//!
//! An agent only ever adds one. Reading, changing, deleting and opening them on GitHub is for the person at the page. They are in the
//! person's own folder, so they stay after a restart, go with the account, and no one else has them.

use crate::{each, hex, now};
use fancy_regex::Regex;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
    time::SystemTime,
};
use studio3d_spools::{Res, keep, no, py::or_text};
use unicode_general_category::{GeneralCategory as G, get_general_category};

/// What must be there, and what may.
const FORMS: [(&str, &[&str], &[&str]); 2] = [
    ("problem", &["title", "happened", "expected"], &["steps"]),
    ("idea", &["title", "want", "why"], &["how"]),
];
/// How many may wait for each person, how many each key may make in a day, and the days one is kept.
const WAITING: usize = 5;
const A_DAY: usize = 10;
const DAYS: f64 = 30.0;
/// What the boxes on the page hold.
const SHORT: usize = 200;
const LONG: usize = 4500;
/// The page adds a line to the first long box, and it must still have room to change something.
const FIRST: usize = LONG - 50;
static ONE: Mutex<()> = Mutex::new(());

/// What GitHub would turn into a call to someone, a link, a picture, or nothing at all. A space in the right place, and it stays plain text.
const MARKUP: [(&str, &str); 14] = [
    (r"([`~])\1{2,}", "$1"),                 // a code block hides the words behind its first mark
    (r"<(?=[!?/A-Za-z])", "< "),             // comments and tags
    (r"&(?=#?\w{1,40};)", "& "),             // characters written as numbers or names
    (r"\](?=[(\[:])", "] "),                 // links, pictures, footnotes
    (r"\[(?=\^)", "[ "),                     // and what they point to
    (r"(?<![A-Za-z0-9])@(?=\w)", "@ "),      // people, but not an email address
    (r"(?m)^([ >*+-]*)#(?=\d)", r"${1}\# "), // "#1" at the start of a line, which would become a heading
    (r"@(?=[0-9a-f]{7,40}(?![\w.]))", "@ "), // a commit of another project
    (r"#(?=\d)", "# "),                      // issues, which "closes #1" would close
    (r"(?i)\b(GH-)(?=\d)", "${1} "),         //
    (r"(?i)(/(?:issues|pulls?|discussions|commits?)/)(?=\w)", "${1} "), // and their addresses
    (r"\$(?=\S)", "$$ "),                    // formulas can be written in white
    (
        "([\u{300}-\u{36f}\u{1ab0}-\u{1aff}\u{1dc0}-\u{1dff}\u{20d0}-\u{20ff}\u{fe20}-\u{fe2f}]{4})[\u{300}-\u{36f}\u{1ab0}-\u{1aff}\u{1dc0}-\u{1dff}\u{20d0}-\u{20ff}\u{fe20}-\u{fe2f}]+",
        "$1",
    ), // accents piled up over other lines
    (" {9,}", "        "),
];

/// Seen as nothing or as a space, though Unicode counts them as letters or marks. Selectors can carry a hidden text.
fn unseen(c: char) -> bool {
    matches!(c, '\u{34f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{2800}' | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}' | '\u{ffa0}' | '\u{e0000}'..='\u{e0fff}')
}

/// Whether it has no shape: control and zero-width characters, and those that turn the direction of the text around.
fn shapeless(c: char) -> bool {
    use G::{Control, Format, PrivateUse, Surrogate, Unassigned};
    matches!(
        get_general_category(c),
        Control | Format | PrivateUse | Surrogate | Unassigned
    )
}

/// Only what a person sees when they read it, both here and on GitHub. The text may come from anywhere, whatever the agent was told.
pub fn clean(text: &str) -> String {
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        let one = |(p, r): &(&str, &'static str)| Some((Regex::new(p).ok()?, *r));
        // the piled up accents go first, before anything looks at what is around them
        let accents = MARKUP[12..13].iter().chain(&MARKUP[..12]).chain(&MARKUP[13..]);
        accents.filter_map(one).collect()
    });
    let text = text.replace("\r\n", "\n");
    let text = text.replace(['\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
    let mut text: String = text
        .chars()
        .filter(|c| "\n\t".contains(*c) || !shapeless(*c))
        .map(|c| {
            let space = c == '\t' || get_general_category(c) == G::SpaceSeparator;
            if space { ' ' } else { c }
        })
        .filter(|c| !unseen(*c))
        .collect();
    for (p, r) in RULES.iter() {
        text = p.replace_all(&text, *r).into_owned();
    }
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    let wordless = |l: &&str| !l.chars().any(char::is_alphanumeric);
    let mut out: Vec<String> = vec![];
    for some in lines.chunk_by(|a, b| wordless(a) == wordless(b)) {
        if wordless(&some[0]) && (some.len() > 2 || some.iter().all(|l| l.is_empty())) {
            out.push(String::new()); // nothing is pushed out of sight
        } else {
            out.extend(some.iter().map(|l| no_table(l)));
        }
    }
    out.join("\n").trim().to_string()
}

/// GitHub leaves out what is in a row beyond the columns of a table. Without the line under its head there is no table.
fn no_table(line: &str) -> String {
    let rule = line.contains(['|', ':']) && line.chars().all(|c| " >|:*+-".contains(c));
    if rule {
        line.replace('-', "\u{2014}")
    } else {
        line.into()
    }
}

/// As the browser counts for its boxes: an emoji is two.
fn size(text: &str) -> usize {
    text.encode_utf16().count()
}

fn is_entry(r: &Value) -> bool {
    let words = r["v"].as_object().is_some_and(|v| v.values().all(Value::is_string));
    FORMS.iter().any(|f| r["kind"] == f.0)
        && r["add"].is_boolean()
        && r["id"].is_string()
        && r["agent"].is_string()
        && r["at"].is_number()
        && words
}

fn fresh(r: &Value, days: f64) -> bool {
    r.as_f64().is_some_and(|at| now() - at < days * 86400.0)
}

/// What is in the file, without what is too old. A damaged one is set aside, for as long as a report is kept, and a new one begins.
fn read(path: &Path) -> Res<(Vec<u8>, Value)> {
    let broken = path.with_extension("broken.json");
    let age = broken
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a.as_secs_f64() >= DAYS * 86400.0) {
        fs::remove_file(&broken).ok();
    }
    let empty = || json!({"waiting": [], "made": {}});
    let was = match fs::read(path) {
        Ok(was) => was,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((vec![], empty())),
        Err(_) => return crate::runtime("the prepared reports can't be read right now"),
    };
    let d: Value = serde_json::from_slice(&was).unwrap_or_default();
    let fine = d["waiting"].as_array().is_some_and(|w| w.iter().all(is_entry));
    let Some(made) = d["made"].as_object().filter(|m| {
        fine && m
            .values()
            .all(|v| v.as_array().is_some_and(|a| a.iter().all(Value::is_number)))
    }) else {
        fs::rename(path, &broken).ok();
        if let Ok(f) = fs::File::options().append(true).open(&broken) {
            f.set_modified(SystemTime::now()).ok();
        }
        return Ok((vec![], empty()));
    };
    let mut out = empty();
    out["waiting"] = each(&d["waiting"]).filter(|r| fresh(&r["at"], DAYS)).cloned().collect();
    for (k, at) in made {
        let today: Vec<Value> = each(at).filter(|t| fresh(t, 1.0)).cloned().collect();
        if !today.is_empty() {
            out["made"][k] = today.into();
        }
    }
    Ok((was, out))
}

/// `must`: a change that can't be saved is an error. Someone who only reads need not hear that old ones could not be taken out.
fn open<T>(out: &Path, must: bool, how: impl FnOnce(&mut Value) -> Res<T>) -> Res<T> {
    let path: PathBuf = out.join("_reports.json");
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let (was, mut d) = read(&path)?;
    let done = how(&mut d)?;
    let same = serde_json::from_slice::<Value>(&was).is_ok_and(|w| w == d);
    if !same && (!was.is_empty() || d["waiting"][0].is_object()) {
        let kept = keep::write(&path, d.to_string(), keep::PRIVATE);
        if kept.is_err() && must {
            return crate::runtime("that could not be saved. The disk may be full");
        }
    }
    Ok(done)
}

/// The newest first. For the person's own page only.
pub fn waiting(out: &Path) -> Res {
    let all = open(out, false, |d| Ok(each(&d["waiting"]).cloned().collect::<Vec<_>>()))?;
    Ok(all.into_iter().rev().collect())
}

pub fn delete(out: &Path, id: &str) -> Res<()> {
    open(out, true, |d| {
        if let Some(all) = d["waiting"].as_array_mut() {
            all.retain(|r| r["id"] != id);
        }
        Ok(())
    })
}

/// Who prepares one.
pub struct By<'a> {
    pub key: &'a str,
    pub name: &'a str,
}

pub fn add(out: &Path, by: &By, kind: &str, given: &Value, details: bool) -> Res {
    let Some((_, must, may)) = FORMS.iter().find(|f| f.0 == kind) else {
        return no("kind is problem or idea");
    };
    let names: Vec<&str> = must.iter().chain(*may).copied().collect();
    let mut wrong: Vec<&str> = given
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k.as_str())
        .filter(|k| !names.contains(k))
        .collect();
    if !wrong.is_empty() {
        wrong.sort_unstable();
        let what = if kind == "idea" { "an idea" } else { "a problem" };
        return no(format!(
            "{} is not on the form for {what}. It has {}",
            wrong.join(", "),
            names.join(", ")
        ));
    }
    let mut v = json!({});
    for name in &names {
        let most = match *name {
            "title" => SHORT,
            n if n == must[1] => FIRST,
            _ => LONG,
        };
        let text = &given[*name];
        if studio3d_spools::py::truthy(text) && !text.is_string() {
            return no(format!("{name} must be text"));
        }
        let mut text = or_text(text);
        if text.chars().count() <= most {
            text = clean(&text); // or cleaning could take long
        }
        if size(&text) > most {
            return no(format!("{name} is too long: {most} characters at most"));
        }
        if *name == "title" {
            text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        v[*name] = text.into();
    }
    let empty: Vec<&str> = must.iter().copied().filter(|n| v[*n] == "").collect();
    if !empty.is_empty() {
        return no(format!("{} must say something", empty.join(", ")));
    }
    open(out, true, |d| {
        if let Some(same) = each(&d["waiting"]).find(|r| r["kind"] == kind && r["v"] == v) {
            return Ok(same.clone());
        }
        if each(&d["waiting"]).count() >= WAITING {
            return no(format!(
                "{WAITING} reports wait for the person already. Ask them to open or delete one first"
            ));
        }
        let mut made: Vec<Value> = each(&d["made"][by.key]).cloned().collect();
        if made.len() >= A_DAY {
            return no(format!(
                "you prepared {A_DAY} reports in a day. That is the most; try again tomorrow"
            ));
        }
        let at = now();
        let r = json!({"id": hex(8), "agent": by.name, "at": at, "kind": kind, "add": details, "v": v});
        if let Some(all) = d["waiting"].as_array_mut() {
            all.push(r.clone());
        }
        made.push(at.into());
        d["made"][by.key] = made.into();
        Ok(r)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_seen_stays() {
        for (from, to) in [
            ("a\u{200b}b\u{202e}c", "abc"),
            ("hello @someone", "hello @ someone"),
            ("closes #12", "closes # 12"),
            ("#12 it", r"\# 12 it"),
            ("```rust\nx", "`rust\nx"),
            ("<img src=x>", "< img src=x>"),
            ("[a](b)", "[a] (b)"),
            ("$x$", "$ x$"),
            ("a|b\n-|-\nc|d|e", "a|b\n\u{2014}|\u{2014}\nc|d|e"),
            ("a\n\n\n\n\nb", "a\n\nb"),
            ("me@example.com", "me@example.com"),
        ] {
            assert_eq!(clean(from), to);
        }
        assert_eq!(clean(&format!("e{}", "\u{301}".repeat(30))).chars().count(), 5);
    }
}
