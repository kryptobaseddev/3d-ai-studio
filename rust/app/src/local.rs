//! The way from this computer's terminal to the app's tools: to the app that runs here, if there is one, so that one program talks to a
//! printer and not two. Without one, the tools run in the terminal's own program.
//!
//! The running app leaves its address and a key in a file only this person can read. The key opens the tools, as for any agent on this
//! computer, and nothing else: it can't press a button for the person.

use crate::{
    App,
    agents::{Call, Reading},
    json_file, serve,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use studio3d_spools::{Ctx, Res, journal, keep, no};

fn file(config: &Path) -> PathBuf {
    config.join("this-computer.json")
}

/// Says where we are. Nobody else may read it.
pub fn open(app: &App, url: &str) -> Res<()> {
    let said = json!({"url": url, "key": app.terminal, "out": app.out});
    Ok(keep::write(&file(&app.ctx.config), said.to_string(), keep::PRIVATE)?)
}

pub fn close(app: &App) {
    let ours = json_file(&file(&app.ctx.config)).is_some_and(|d| d["key"] == app.terminal.as_str());
    if ours {
        fs::remove_file(file(&app.ctx.config)).ok();
    }
}

pub enum Way {
    /// the tools run here
    Here(Box<Call>),
    /// the app runs, and its tools with it
    There { url: String, key: String },
}

impl Way {
    /// `out`: the folder of the app that is meant. Left out, it is the running one's, or the usual one.
    pub fn find(ctx: &Ctx, out: Option<&Path>, usual: &Path) -> Res<Self> {
        let named = out.map(std::path::absolute).transpose()?;
        if let Some(d) = json_file(&file(&ctx.config)) {
            let word = |k: &str| d[k].as_str().unwrap_or_default().to_string();
            let same = named.as_ref().is_none_or(|o| *o == Path::new(&word("out")));
            let way = Self::There {
                url: word("url"),
                key: word("key"),
            };
            // one that was killed leaves its file behind, and then nobody answers
            let ping = json!({"jsonrpc": "2.0", "id": 0, "method": "ping"});
            if same && way.ask(&ping, false).is_some_and(|r| r["result"].is_object()) {
                return Ok(way);
            }
        }
        let app = App::new(ctx.clone(), named.as_deref().unwrap_or(usual), None, None)?;
        Ok(Self::Here(Box::new(Call::here(&app)?)))
    }

    /// One message, and the reply when it has one.
    pub fn ask(&self, msg: &Value, every: bool) -> Option<Value> {
        let msg = with_whole_paths(msg);
        match self {
            Self::Here(call) => call.reply(&msg, every),
            Self::There { url, key } => {
                let got = serve::post(
                    &format!("{url}/terminal"),
                    &[("X-Terminal-Key", key), ("X-Every", if every { "1" } else { "" })],
                    &msg,
                );
                match got {
                    Some((200, r)) => Some(r),
                    Some((202, _)) => None,
                    _ => {
                        let id = msg.get("id")?;
                        let why = "the app stopped while it did this. Look whether it happened before you try again";
                        Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": why}}))
                    }
                }
            }
        }
    }

    pub fn end(&self) {
        if let Self::Here(call) = self {
            call.desk.app.end(false);
        }
    }
}

/// What the terminal's own printer commands may ask of the running app. Nothing here starts a print or moves a printer.
const PRINTER: [&str; 5] = [
    "printer.list_printers",
    "printer.read",
    "printer.control",
    "printer.set_filament",
    "printer.request_start",
];

/// Does it in the running app, which has the connection to the printer. None: no app runs here.
pub fn printer(ctx: &Ctx, name: &str, args: &Value) -> Option<Res> {
    if !PRINTER.contains(&name) {
        return None;
    }
    let d = json_file(&file(&ctx.config))?;
    let word = |k: &str| d[k].as_str().unwrap_or_default();
    let ask = |m: &Value| {
        serve::post(
            &format!("{}/terminal", word("url")),
            &[("X-Terminal-Key", word("key"))],
            m,
        )
    };
    ask(&json!({"call": ""}))?; // a file left behind by one that was killed
    Some(match ask(&json!({"call": name, "args": args})) {
        Some((200, mut r)) if r["error"].is_null() => Ok(r["said"].take()),
        Some((_, r)) => no(r["error"].as_str().unwrap_or("the app refused")),
        None => no("the app stopped while it did this. Look whether it happened before you try again"),
    })
}

/// The app may run in another folder, so a file named from this one gets its whole path.
fn with_whole_paths(msg: &Value) -> Value {
    fn walk(v: &mut Value) {
        match v {
            Value::String(s) if s.len() < 1000 && !s.starts_with('/') && s.contains('.') => {
                let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
                let full = s
                    .strip_prefix("~/")
                    .map_or_else(|| env::current_dir().unwrap_or_default().join(&*s), |r| home.join(r));
                if full.is_file() {
                    *s = full.to_string_lossy().into_owned();
                }
            }
            Value::Array(all) => all.iter_mut().for_each(walk),
            Value::Object(all) => all.values_mut().for_each(walk),
            _ => {}
        }
    }
    let mut msg = msg.clone();
    if msg["method"] == "tools/call" {
        walk(&mut msg["params"]["arguments"]);
    }
    msg
}

/// Runs one tool to its end. Ok: MCP content. Err: what the tool said went wrong.
pub fn run(way: &Way, tool: &str, inputs: &Value) -> Reading {
    let ask = |name: &str, given: &Value| -> Reading {
        let msg =
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": given}});
        let r = way.ask(&msg, true).unwrap_or_default();
        if let Some(why) = r["error"]["message"].as_str() {
            return Err(why.into());
        }
        let said = r["result"]["content"].as_array().cloned().unwrap_or_default();
        if r["result"]["isError"] == true {
            return Err(said.iter().filter_map(|b| b["text"].as_str()).collect());
        }
        Ok(said)
    };
    let mut got = ask(tool, inputs)?;
    loop {
        let first = got.first().and_then(|b| b["text"].as_str()).unwrap_or_default();
        let going = serde_json::from_str::<Value>(first).unwrap_or_default();
        let Some(id) = going["working"].as_str() else {
            return Ok(got);
        };
        got = ask("work_wait", &json!({"id": id}))?;
    }
}

/// A call from the terminal that reached the running app.
pub fn answer(app: &Arc<App>, msg: &Value, every: bool) -> Option<Value> {
    if let Some(name) = msg["call"].as_str() {
        let said = if PRINTER.contains(&name) {
            app.ask(name, msg["args"].clone())
        } else {
            no("not from a terminal")
        };
        return Some(match said {
            Ok(v) => json!({"said": v}),
            Err(e) => json!({"error": e.words()}),
        });
    }
    match Call::here(app) {
        Ok(call) => call.reply(msg, every),
        Err(e) => {
            journal::line("agents.failed", &json!({"error": journal::kind(&e)}));
            let id = msg.get("id")?;
            Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": e.words()}}))
        }
    }
}
