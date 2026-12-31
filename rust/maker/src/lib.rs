//! What the chat works with (docs/MAKER.md). The Python version in harness/studio3d/maker is the reference the tests compare against.

pub mod keys;
mod meshy;
mod web;

use serde_json::Value;
use studio3d_spools::{Ctx, Res, must, py::Obj};

/// The Python function of this name, for the parts of the app that are still Python.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let word = |k: &str| a.get(k).and_then(Value::as_str);
    let needs = |k: &str| must(a, k).map(|v| v.as_str().unwrap_or_default());
    Some(match name {
        "keys.get" => needs("service").and_then(|s| Ok(keys::get(ctx, s)?.into())),
        "keys._keep" => needs("service").and_then(|s| keys::keep(ctx, s, word("key").unwrap_or_default())),
        "keys.model" => needs("key").map(keys::model),
        "keys._try" => needs("service").and_then(|s| Ok(keys::test(s, needs("key")?))),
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
