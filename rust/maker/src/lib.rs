//! What the chat works with (docs/MAKER.md). The Python version in harness/studio3d/maker is the reference the tests compare against.

pub mod asks;
pub mod blender;
pub mod engines;
pub mod extras;
pub mod keys;
mod mcp;
pub mod meshy;
pub mod orca;
mod setup;
pub mod web;

use serde_json::{Value, json};
use std::path::Path;
use studio3d_spools::{Ctx, Res, must, py::Obj};

/// The Python function of this name, for the parts of the app that are still Python.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let word = |k: &str| a.get(k).and_then(Value::as_str);
    let needs = |k: &str| must(a, k).map(|v| v.as_str().unwrap_or_default());
    let yes = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or_default();
    let root = Path::new(word("root").unwrap_or_default());
    Some(match name {
        "asks.pending" => asks::pending(root),
        "asks._claim" => {
            let w = |k: &str| word(k).unwrap_or_default();
            let cost = a.get("cost").unwrap_or(&Value::Null);
            asks::claim(root, w("chat"), w("text"), w("what"), cost, yes("once"))
        }
        "asks.state" => asks::state(root, word("aid").unwrap_or_default()),
        "asks.answer" => asks::answer(root, word("aid").unwrap_or_default(), yes("yes"), yes("only_waiting")),
        "engines.ready" => Ok(engines::ready(ctx, word("engine").unwrap_or_default()).into()),
        "engines.status" => Ok(engines::status(ctx)),
        "engines.set_up_blender" => Ok(engines::set_up(ctx, yes("wait"))),
        "engines.remove_blender" => engines::remove(ctx),
        "engines.sculta_guide" => engines::guide(ctx, word("topic").unwrap_or("short")),
        "engines._run" => {
            let none = json!({});
            let params = a.get("params").filter(|p| p.is_object()).unwrap_or(&none);
            let seconds = a.get("timeout").and_then(Value::as_f64).unwrap_or(240.0);
            let job = engines::Job::new(
                word("script").unwrap_or_default(),
                params,
                word("start").map(Path::new),
                seconds,
            );
            needs("into").and_then(|d| engines::run(ctx, word("engine").unwrap_or_default(), job, d.as_ref()))
        }
        "extras._talk" => {
            let command = a.get("command").and_then(Value::as_array).into_iter().flatten();
            let command: Vec<String> = command.filter_map(|v| v.as_str().map(String::from)).collect();
            let args = a
                .get("args")
                .filter(|v| v.is_object())
                .cloned()
                .unwrap_or_else(|| json!({}));
            let tool = word("tool").map(|t| (t, &args));
            extras::talk(
                ctx,
                word("service").unwrap_or_default(),
                &command,
                tool,
                yes("again"),
                yes("wait"),
            )
        }
        "extras._hang_up" => {
            extras::close();
            Ok(Value::Null)
        }
        "extras.list_tools" => extras::list_tools(ctx, word("service").unwrap_or_default()),
        "extras.call" => {
            needs("service").and_then(|s| extras::call(ctx, s, needs("tool")?, a.get("args").unwrap_or(&Value::Null)))
        }
        "extras.add_on" => Ok(blender::add_on(ctx)),
        "extras.test_blender" => Ok(blender::test(ctx)),
        "keys.status" => keys::status(ctx),
        "keys.set_blender" => blender::switch(ctx, yes("on")),
        "keys.blender_command" => Ok(json!(blender::command(ctx))),
        "keys.get" => needs("service").and_then(|s| Ok(keys::get(ctx, s)?.into())),
        "keys._keep" => needs("service").and_then(|s| keys::keep(ctx, s, word("key").unwrap_or_default())),
        "keys.model" => needs("key").map(keys::model),
        "keys._try" => needs("service").and_then(|s| Ok(keys::test(s, needs("key")?))),
        "meshy.hold" => {
            meshy::hold(yes("on"));
            Ok(Value::Null)
        }
        "meshy.unfinished" => Ok(meshy::unfinished().into()),
        "meshy.balance" => Ok(meshy::balance(ctx)),
        "meshy.start" => meshy::start(ctx, word("photo"), word("words")),
        "meshy.start_picture" => needs("words").and_then(|w| meshy::start_picture(ctx, w, word("photo"))),
        "meshy._look" => needs("task").and_then(|t| meshy::look(ctx, t)),
        "meshy._download" => meshy::download(
            word("url"),
            word("what").unwrap_or_default(),
            word("to").unwrap_or_default().as_ref(),
            a.get("most").and_then(Value::as_u64).unwrap_or(0),
        ),
        _ => return None,
    })
}
