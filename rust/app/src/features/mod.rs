//! One module per area. Each has a `route` for what the screens ask and a `tool` for outside agents.
//!
//! A route in the first half of a module needs a signed-in person, so it is the place for a button that must be pressed by one: neither
//! the chat nor an agent can call it. Those after `private` are the other way round: only the web server itself can call them.

mod account;
mod add;
pub mod backups;
mod calibrate;
mod costs;
mod designs;
mod files;
mod find;
mod joints;
pub mod knowledge;
pub mod library;
mod maker;
mod notices;
mod plates;
mod printers;
pub mod printing;
pub mod report;
mod settings;
mod shelf;
pub mod spools;
mod templates;
mod tools;
pub mod updates;
mod workshop;

use crate::{
    App, Desk, Reply, Request, Said,
    agents::{Call, Out, words},
    each,
};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};
use studio3d_designs::list;
use studio3d_spools::{
    Res,
    py::{Obj, at, or_text, text, truthy},
};

/// Which area an address belongs to, and its answer.
pub fn route(r: &Request, private: bool) -> Option<(&'static str, Res<Reply>)> {
    type Route = fn(&Request, &str, bool) -> Said;
    const ALL: [(&str, Route); 23] = [
        ("account", account::route),
        ("add", add::route),
        ("backups", backups::route),
        ("calibrate", calibrate::route),
        ("costs", costs::route),
        ("designs", designs::route),
        ("find", find::route),
        ("knowledge", knowledge::route),
        ("library", library::route),
        ("log", crate::log::route),
        ("maker", maker::route),
        ("notices", notices::route),
        ("plates", plates::route),
        ("printers", printers::route),
        ("printing", printing::route),
        ("report", report::route),
        ("print-settings", settings::route),
        ("shelf", shelf::route),
        ("spools", spools::route),
        ("templates", templates::route),
        ("tools", tools::route),
        ("updates", updates::route),
        ("alive", alive),
    ];
    let method = if r.method == "HEAD" { "GET" } else { &r.method };
    let asked = format!("{method} {}", r.path);
    ALL.iter()
        .find_map(|(name, route)| Some((*name, route(r, &asked, private)?)))
}

/// Pages ask this to know when the app is away, back, or about to be updated.
fn alive(_: &Request, asked: &str, private: bool) -> Said {
    (private && asked == "GET /api/alive").then(|| Ok(json!({"ok": true, "updating": updates::busy()}).into()))
}

/// Runs a tool. None: there is none by that name.
pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    type Run = fn(&Call, &str, &Obj) -> Option<Res<Out>>;
    const ALL: [Run; 22] = [
        add::tool,
        backups::tool,
        calibrate::tool,
        costs::tool,
        designs::tool,
        files::tool,
        find::tool,
        joints::tool,
        knowledge::tool,
        library::tool,
        crate::log::tool,
        maker::tool,
        plates::tool,
        printers::tool,
        printing::tool,
        report::tool,
        settings::tool,
        shelf::tool,
        spools::tool,
        templates::tool,
        tools::tool,
        workshop::tool,
    ];
    ALL.iter()
        .find_map(|run| run(c, name, a))
        .or_else(|| updates::tool(c, name))
}

/// What runs by itself for as long as the app does.
pub fn start(app: &Arc<App>) {
    find::start(app);
    printers::start(app);
    crate::work::recover(app);
    backups::start(app);
    updates::start(app);
}

/// Notes something for people's phones. It must never stop what it is about.
pub fn told(desk: &Desk, name: &str, a: Value) {
    if let Err(e) = desk.app.ask(name, a) {
        studio3d_spools::journal::line(
            "notifications.unnoted",
            &json!({"error": studio3d_spools::journal::kind(&e)}),
        );
        eprintln!("{name}: {}", e.words());
    }
}

/// Text and, where there is one, a picture.
fn with_picture(v: &Value, path: Option<&Path>) -> Res<Out> {
    let mut out = vec![words(v)];
    if let Some(p) = path.filter(|p| p.is_file()) {
        out.push(crate::agents::picture(p)?);
    }
    Ok(Out::Blocks(out))
}

/// A string of the call, or this.
fn word(a: &Obj, k: &str, usual: &str) -> String {
    match at(a, k) {
        Value::Null => usual.into(),
        v => text(v),
    }
}

/// Settings as a page or an agent gave them, with every file's name swapped for what `find` returns.
fn with_paths(t: &list::Tool, given: &Obj, find: &dyn Fn(&str) -> Res<Value>) -> Res<Obj> {
    let mut out = given.clone();
    for p in &t.params {
        let Some(v) = out.get_mut(list::name_of(p)).filter(|v| truthy(v)) else {
            continue;
        };
        if list::files_of(p).is_some() {
            *v = find(&text(v))?;
        } else if list::kind_of(p) == "items" && v.is_array() {
            *v = files_in(v, find)?.into();
        }
    }
    Ok(out)
}

/// The words and pictures of a list, with every picture's name swapped.
fn files_in(items: &Value, find: &dyn Fn(&str) -> Res<Value>) -> Res<Vec<Value>> {
    let one = |x: &Value| {
        let mut x = x.clone();
        if x.is_object() && truthy(&x["picture"]) {
            x["picture"] = find(&or_text(&x["picture"]))?;
        }
        Ok(x)
    };
    each(items).map(one).collect()
}

/// The words of a search, all of which must be in the text.
fn all_in(words: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    words.to_lowercase().split_whitespace().all(|w| text.contains(w))
}
