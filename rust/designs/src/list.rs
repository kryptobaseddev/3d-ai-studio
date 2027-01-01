//! What there is to make: the built-in tools and every template a person can use, all described the same way.
//! Twin of the first half of harness/studio3d/tools/core.py. The built-in ones are listed in `tools/tools.json`.

use crate::{Me, templates};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, PoisonError},
};
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, at, or_text, repr, text, truthy},
};

pub const GROUPS: [(&str, &str); 8] = [
    ("names", "Names and gifts"),
    ("pictures", "Pictures"),
    ("home", "Home and storage"),
    ("parts", "Parts and fixings"),
    ("play", "Games and toys"),
    ("wear", "Wear and dress up"),
    ("change", "Change a model"),
    ("sell", "Sell your prints"),
];

pub fn is_group(v: &Value) -> bool {
    GROUPS.iter().any(|(id, _)| v == *id)
}

/// What a design is made from.
pub enum Kind {
    /// a tool in rust/tools
    Built,
    Recipe(Value),
    /// a script from the chat
    Script(String),
    /// a built-in tool with choices already made, and the files kept for it
    Saved(Arc<Tool>, Vec<(String, PathBuf)>),
}

pub struct Tool {
    pub id: String,
    pub name: String,
    pub group: String,
    pub blurb: String,
    pub keywords: String,
    pub covers: Vec<String>,
    /// makes an answer, not a model
    pub answers: bool,
    /// the person's own model: the app may turn it to its best side
    pub free: bool,
    pub params: Vec<Obj>,
    /// print settings it was designed for; the person's own go on top
    pub print_with: Obj,
    pub kind: Kind,
}

impl Tool {
    pub fn public(&self) -> Value {
        let params = self.params.iter().map(|p| {
            let mut p = p.clone();
            p.shift_remove("filled");
            p
        });
        json!({"id": self.id, "name": self.name, "group": self.group, "blurb": self.blurb,
               "makes": if self.answers { "answer" } else { "model" }, "keywords": self.keywords,
               "params": params.collect::<Vec<_>>()})
    }

    pub fn has(&self, setting: &str) -> bool {
        self.params.iter().any(|p| name_of(p) == setting)
    }

    /// Whether every one of these settings is still there.
    pub fn takes(&self, given: &Obj) -> bool {
        given.keys().all(|k| self.has(k))
    }
}

pub fn name_of(p: &Obj) -> &str {
    at(p, "name").as_str().unwrap_or_default()
}

pub fn kind_of(p: &Obj) -> &str {
    at(p, "type").as_str().unwrap_or_default()
}

/// The endings of the files a setting takes, for one that takes a file.
pub fn files_of(p: &Obj) -> Option<Vec<&str>> {
    let all = studio3d_tools::forms::endings(kind_of(p))?;
    Some(all.to_vec())
}

/// Sets one word of a setting. What is off or missing isn't written at all.
pub fn set(p: &mut Obj, k: &str, v: Value) {
    if k != "default" && (v.is_null() || v == false) {
        p.shift_remove(k);
    } else {
        p.insert(k.into(), v);
    }
}

fn read(d: &Value) -> Option<Tool> {
    let word = |k: &str| d[k].as_str().map(String::from);
    let all = |k: &str| d[k].as_array().into_iter().flatten();
    Some(Tool {
        id: word("id")?,
        name: word("name")?,
        group: word("group")?,
        blurb: word("blurb")?,
        keywords: word("keywords")?,
        covers: all("covers").filter_map(Value::as_str).map(String::from).collect(),
        answers: d["makes"] == "answer",
        free: d["free"] == true,
        params: all("params").filter_map(Value::as_object).cloned().collect(),
        print_with: d["print_with"].as_object().cloned().unwrap_or_default(),
        kind: Kind::Built,
    })
}

/// The tools that come with the app, in the order they are shown.
pub fn built_in(ctx: &Ctx) -> Res<&'static [Arc<Tool>]> {
    static ALL: OnceLock<Vec<Arc<Tool>>> = OnceLock::new();
    if let Some(all) = ALL.get() {
        return Ok(all);
    }
    let broken = |e: String| Fail::Broken(format!("the list of design tools: {e}"));
    let body = std::fs::read(ctx.data.join("tools").join("tools.json")).map_err(|e| broken(e.to_string()))?;
    let all: Vec<Value> = serde_json::from_slice(&body).map_err(|e| broken(e.to_string()))?;
    let all: Option<Vec<_>> = all.iter().map(|d| read(d).map(Arc::new)).collect();
    let all = all.ok_or_else(|| broken("a tool has no name".into()))?;
    Ok(ALL.get_or_init(|| all))
}

pub fn tool(ctx: &Ctx, id: &str) -> Res<Option<Arc<Tool>>> {
    Ok(built_in(ctx)?.iter().find(|t| t.id == id).cloned())
}

/// The built-in tools and the templates this person can use.
pub fn every(ctx: &Ctx, me: &Me) -> Res<Vec<Arc<Tool>>> {
    let mut all = built_in(ctx)?.to_vec();
    all.extend(templates::tools(ctx, me)?);
    Ok(all)
}

pub fn catalog(ctx: &Ctx, me: &Me) -> Res {
    let groups: Vec<Value> = GROUPS
        .iter()
        .map(|(id, name)| json!({"id": id, "name": name}))
        .collect();
    let tools: Vec<Value> = every(ctx, me)?.iter().map(|t| t.public()).collect();
    Ok(json!({"groups": groups, "tools": tools}))
}

const SMALL: [&str; 17] = [
    "a", "an", "the", "for", "my", "me", "to", "of", "with", "make", "i", "want", "and", "it", "3d", "print", "",
];

/// Whether one of the words in `text` starts with `stem`.
fn starts(text: &str, stem: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(stem)
        .any(|(i, _)| !text[..i].chars().next_back().is_some_and(word))
}

/// Best matches first. No words list everything.
pub fn find(ctx: &Ctx, me: &Me, query: &str, group: Option<&str>) -> Res<Vec<Value>> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|w| !SMALL.contains(w))
        .collect();
    let hidden = studio3d_shelf::marks(ctx, &me.id)?["hide"].clone();
    let hidden = hidden.as_array().cloned().unwrap_or_default();
    let mut hits = vec![];
    for t in every(ctx, me)? {
        if hidden.iter().any(|h| *h == t.id) || group.is_some_and(|g| t.group != g) {
            continue;
        }
        let texts = [
            (format!("{} {}", t.id, t.name), 5),
            (t.keywords.clone(), 3),
            (t.covers.join(" "), 2),
            (t.blurb.clone(), 1),
        ]
        .map(|(s, n)| (s.to_lowercase().replace('_', " "), n));
        let score: i32 = words
            .iter()
            .map(|w| {
                if w.len() > 3 {
                    w.strip_suffix('s').unwrap_or(w)
                } else {
                    w
                }
            })
            .flat_map(|stem| texts.iter().filter(move |(s, _)| starts(s, stem)).map(|(_, n)| n))
            .sum();
        if score > 0 || words.is_empty() {
            hits.push((score, t));
        }
    }
    hits.sort_by_key(|(score, _)| -score);
    let card = |t: &Tool| json!({"id": t.id, "name": t.name, "group": t.group, "blurb": t.blurb});
    Ok(hits.iter().map(|(_, t)| card(t)).collect())
}

pub fn get(ctx: &Ctx, me: &Me, id: &str) -> Res<Arc<Tool>> {
    if let Some(t) = tool(ctx, id)? {
        return Ok(t);
    }
    if let Some(t) = templates::tool(ctx, me, id)? {
        return Ok(t);
    }
    let near = find(ctx, me, &id.replace('_', " "), None)?;
    let near: Vec<&str> = near.iter().take(5).filter_map(|h| h["id"].as_str()).collect();
    let near = if near.is_empty() {
        String::new()
    } else {
        format!("; try {}", near.join(", "))
    };
    no(format!("there is no tool called {}{near}", repr(&id.into())))
}

/// The tool for settings that were saved earlier. A template may have changed since, or been deleted by whoever shared it.
pub fn made_with(ctx: &Ctx, me: &Me, id: &str, params: &Obj) -> Res<Arc<Tool>> {
    if tool(ctx, id)?.is_none()
        && let Some(t) = templates::fitting(ctx, me, id, params)?
    {
        return Ok(t);
    }
    get(ctx, me, id)
}

// ---- the settings of a template

/// A setting as a template file describes it, checked word by word.
pub fn setting(d: &Value) -> Res<Obj> {
    const ALLOWED: [&str; 13] = [
        "name", "type", "label", "default", "min", "max", "step", "unit", "choices", "help", "required", "advanced",
        "show_if",
    ];
    let short = |s: &str| {
        s.len() <= 31
            && s.starts_with(|c: char| c.is_ascii_lowercase())
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    let Some(d) = d.as_object().filter(|d| at(d, "name").as_str().is_some_and(short)) else {
        return no("each setting needs a short lowercase name");
    };
    let name = name_of(d);
    let mut odd: Vec<&str> = d.keys().map(String::as_str).filter(|k| !ALLOWED.contains(k)).collect();
    if !odd.is_empty() {
        odd.sort_unstable();
        return no(format!(
            "a setting has no {}",
            odd.join(", ").chars().take(60).collect::<String>()
        ));
    }
    let kind = kind_of(d);
    if !["number", "integer", "text", "bool", "choice", "color"].contains(&kind) {
        return no("a setting is a number, integer, text, bool, choice or color");
    }
    let label = d
        .get("label")
        .cloned()
        .unwrap_or_else(|| capital(&name.replace('_', " ")).into());
    let words = |k: &str| d.get(k).is_none_or(Value::is_string);
    let Some(label) = label.as_str().filter(|_| words("unit") && words("help")) else {
        return no(format!("{name}: labels are words"));
    };
    let mut p = Obj::new();
    for (k, v) in [
        ("name", json!(name)),
        ("type", json!(kind)),
        ("label", json!(label.chars().take(60).collect::<String>())),
    ] {
        p.insert(k.into(), v);
    }
    set(&mut p, "default", at(d, "default").clone());
    for k in ["min", "max", "step", "unit", "help", "required", "advanced"] {
        if k != "min" || kind != "text" {
            set(&mut p, k, at(d, k).clone());
        }
    }
    let num = |k: &str| at(d, k).as_f64();
    if ["number", "integer"].contains(&kind) {
        let fine = (num("min").zip(num("max")).zip(num("default"))).is_some_and(|((lo, hi), v)| lo <= v && v <= hi);
        if !fine {
            return no(format!("{name} needs min, max and a default between them"));
        }
    }
    if kind == "choice" {
        let c = at(d, "choices").as_array().filter(|c| (2..=40).contains(&c.len()));
        let Some(c) = c else {
            return no(format!("{name} needs 2 to 40 choices"));
        };
        let of = |x: &Value| {
            if x.is_object() {
                x.clone()
            } else {
                json!({"value": text(x), "label": capital(&text(x).replace('_', " "))})
            }
        };
        let c: Vec<Value> = c.iter().map(of).collect();
        let whole =
            |x: &Value| x.as_object().is_some_and(|x| x.len() == 2) && x["value"].is_string() && x["label"].is_string();
        if !c.iter().all(whole) {
            return no(format!("{name}: a choice has a value and a label"));
        }
        p.insert("choices".into(), c.into());
    } else {
        set(&mut p, "choices", at(d, "choices").clone());
    }
    let show = at(d, "show_if");
    if !show.is_null() && !show.as_object().is_some_and(|s| s.values().all(Value::is_array)) {
        return no(format!("{name}: show_if names a setting and a list of values"));
    }
    set(&mut p, "show_if", show.clone());
    if kind == "text" {
        let most = num("max").map_or(60, |m| (m as i64).min(200));
        let default = d.get("default").map_or_else(String::new, text);
        p.insert("max".into(), most.into());
        p.insert("default".into(), default.chars().take(200).collect::<String>().into());
    }
    p.insert("filled".into(), true.into());
    if kind != "text" && !at(&p, "default").is_null() {
        let v = value(&p, at(&p, "default"))?;
        p.insert("default".into(), v);
    }
    Ok(p)
}

/// "wall thickness" to "Wall thickness".
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    let first = c.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    first + &c.as_str().to_lowercase()
}

pub fn value(p: &Obj, v: &Value) -> Res {
    studio3d_tools::forms::read(p, v).map_err(Fail::Value)
}

/// Every setting with its value.
pub fn values(t: &Tool, given: &Obj) -> Res<Obj> {
    studio3d_tools::forms::read_all(&t.name, &t.params, given).map_err(Fail::Value)
}

// ---- templates that were read already, so a screen with hundreds of them opens at once

type Read = (PathBuf, u128, Arc<Tool>);

fn known() -> std::sync::MutexGuard<'static, Vec<Read>> {
    static KNOWN: Mutex<Vec<Read>> = Mutex::new(vec![]);
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The template in a folder. None for a damaged one, which never takes the rest down.
pub fn in_folder(ctx: &Ctx, folder: &std::path::Path) -> Option<Arc<Tool>> {
    let path = folder.join("template.json");
    let when = std::fs::metadata(&path).ok()?.modified().ok()?;
    let when = when.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    if let Some((_, _, t)) = known().iter().find(|(p, w, _)| *p == path && *w == when) {
        return Some(t.clone());
    }
    let t = Arc::new(of(ctx, &studio3d_prints::json_file(&path)?, folder).ok()?);
    let mut all = known();
    all.retain(|(p, ..)| *p != path);
    if all.len() >= 2000 {
        all.clear();
    }
    all.push((path, when, t.clone()));
    Some(t)
}

/// A template's data as the same kind of tool the built-in ones are.
pub fn of(ctx: &Ctx, d: &Obj, folder: &std::path::Path) -> Res<Tool> {
    let must = |k: &str| {
        at(d, k)
            .as_str()
            .map(String::from)
            .ok_or_else(|| Fail::Missing(k.into()))
    };
    let mut t = Tool {
        id: must("id")?,
        name: must("name")?,
        group: must("group")?,
        blurb: or_text(at(d, "blurb")),
        keywords: or_text(at(d, "keywords")),
        covers: vec![],
        answers: false,
        free: false,
        params: vec![],
        print_with: Obj::new(),
        kind: Kind::Script(or_text(at(d, "script"))),
    };
    if d.contains_key("recipe") || d.contains_key("script") {
        let all = at(d, "params").as_array().into_iter().flatten();
        t.params = all.map(setting).collect::<Res<_>>()?;
        t.free = !d.contains_key("recipe");
        if !t.free {
            t.kind = Kind::Recipe(at(d, "recipe").clone());
        }
        return Ok(t);
    }
    let base = must("base")?;
    let base =
        tool(ctx, &base)?.ok_or_else(|| Fail::Value("that template needs a design this app doesn't have".into()))?;
    let (ask, values) = (at(d, "ask"), at(d, "values").as_object());
    let mut saved = vec![];
    for q in &base.params {
        let (k, mut p) = (name_of(q), q.clone());
        let v = values.and_then(|v| v.get(k));
        if files_of(q).is_some() && v.is_some_and(truthy) {
            saved.push((k.to_string(), folder.join(text(v.unwrap_or(&Value::Null)))));
            set(&mut p, "required", Value::Null);
            p.insert(
                "help".into(),
                "Leave empty to use the one saved in this template.".into(),
            );
        } else if let Some(v) = v {
            p.insert("default".into(), value(q, v)?);
            set(&mut p, "required", (truthy(at(q, "required")) && v == "").into());
        }
        if let Some(ask) = ask.as_array() {
            set(&mut p, "advanced", (!ask.iter().any(|a| a == k)).into());
        }
        p.insert("filled".into(), true.into());
        t.params.push(p);
    }
    (t.answers, t.free) = (base.answers, base.free);
    t.kind = Kind::Saved(base, saved);
    Ok(t)
}
