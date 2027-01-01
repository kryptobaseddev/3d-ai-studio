//! CHANGELOG.md as data. Twin of app/changelog.py, which the website still uses.

use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

pub fn time(at: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(at).ok()
}

/// Newest first, as written. Lines written any other way are left out: a newer version's file comes from the internet.
pub fn releases(text: &str) -> Vec<Value> {
    static HEAD: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"^## ([0-9]{4}-[0-9]{2}-[0-9]{2}) ([0-9]{2}:[0-9]{2}) (.+)$").ok());
    static ITEM: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"^- (New|Better|Fixed): (?:\*\*(.+?)\*\* ?)?(.*)$").ok());
    let mut found: Vec<Value> = vec![];
    for line in text.lines() {
        if let Some(m) = HEAD.as_ref().and_then(|r| r.captures(line)) {
            found.push(json!({"at": format!("{}T{}:00Z", &m[1], &m[2]), "title": m[3].trim(), "items": []}));
        } else if let Some(m) = ITEM.as_ref().and_then(|r| r.captures(line))
            && let Some(items) = found.last_mut().and_then(|r| r["items"].as_array_mut())
        {
            let name = m.get(2).map(|n| n.as_str());
            items.push(json!({"kind": m[1].to_lowercase(), "name": name, "text": m[3].trim()}));
        }
    }
    found.retain(|r| r["items"][0].is_object() && r["at"].as_str().and_then(time).is_some());
    found
}

/// Each with the version that brought it and when that came out, as far as known, newest version first. The time in the file only tells
/// entries apart: two that were written side by side can come out in the other order.
pub fn numbered(mut found: Vec<Value>, notes: &Value) -> Vec<Value> {
    for r in &mut found {
        let n = &notes[r["at"].as_str().unwrap_or_default()];
        r["version"] = n["version"].clone();
        r["out"] = if n["at"].is_string() {
            n["at"].clone()
        } else {
            r["at"].clone()
        };
    }
    let key = |r: &Value| ["out", "at"].map(|k| r[k].as_str().unwrap_or_default().to_string());
    found.sort_by_key(|r| std::cmp::Reverse(key(r)));
    found
}
