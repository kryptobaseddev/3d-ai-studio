//! What a license lets someone do, in plain words. Never a guess: an unknown license says so.

use serde_json::{Value, json};
use std::collections::HashSet;

const SHORT: [&str; 13] = [
    "by",
    "nc",
    "nd",
    "sa",
    "1",
    "2",
    "3",
    "4",
    "0",
    "5",
    "intl",
    "international",
    "",
];

/// {name, sell, change, credit, plain}. True yes, False no, None unknown.
pub fn explain(text: &str) -> Value {
    let name: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect();
    if name.is_empty() {
        return Value::Null;
    }
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit())
        .filter(|w| !w.is_empty())
        .collect();
    let t = words.join(" ");
    let words: HashSet<&str> = words.into_iter().collect();
    let has = |w: &str| words.contains(w);

    if t.contains("public domain") || has("cc0") {
        return out(&name, true, Change::Yes, false);
    }
    if t.contains("creative commons")
        || has("cc")
        || has("attribution")
        || has("by") && words.iter().all(|w| SHORT.contains(w))
    {
        let nc = has("noncommercial") || t.contains("non commercial") || has("nc");
        let nd = has("noderivatives")
            || has("noderivs")
            || t.contains("no derivatives")
            || t.contains("no derivs")
            || has("nd");
        let sa = has("sharealike") || t.contains("share alike") || has("sa");
        if has("attribution") || has("by") {
            let change = if nd {
                Change::No
            } else if sa {
                Change::Same
            } else {
                Change::Yes
            };
            return out(&name, !nc, change, true);
        }
    }
    if t.contains("all rights reserved") || t.contains("standard digital file") {
        return json!({"name": name, "sell": false, "change": false, "credit": true, "share": false,
            "plain": "Print it for yourself only. Don't sell prints, and don't share the file or changed versions."});
    }
    json!({"name": name, "sell": null, "change": null, "credit": null,
        "plain": "Read this license on the model's page before you sell or share anything."})
}

#[derive(PartialEq)]
enum Change {
    Yes,
    No,
    Same,
}

fn out(name: &str, sell: bool, change: Change, credit: bool) -> Value {
    let mut parts = vec![
        "You can print it for yourself.",
        if sell {
            "You can sell prints."
        } else {
            "Don't sell prints of it."
        },
    ];
    match change {
        Change::No => parts.push("Don't share changed versions."),
        Change::Same => parts.push("Share changed versions under this same license."),
        Change::Yes => {}
    }
    if credit {
        parts.push("Name the creator when you share it.");
    }
    json!({"name": name, "sell": sell, "change": change != Change::No, "credit": credit, "plain": parts.join(" ")})
}
