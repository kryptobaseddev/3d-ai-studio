//! The chat: what Claude and other agents can do to a model, a print, a printer or the filament, one step at a time. The conversation
//! itself is in the web server. This stands on every other part, so it also knows them all by name.
//!
//! The Python version in harness/studio3d/maker is the reference the tests compare against.

pub mod attach;
mod data;
mod find;
pub mod fits;
pub mod line;
mod look;
pub mod room;
pub mod shape;
pub mod shop;
pub mod tools;
pub mod views;
pub mod work;

use line::Line;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};
use studio3d_spools::{
    Ctx, Res,
    py::{Obj, at, or_text},
};
use work::{Desk, Work};

/// Runs one function of any part, by its Python name.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Res {
    own(ctx, name, a)
        .or_else(|| studio3d_find::call(ctx, name, a))
        .or_else(|| studio3d_designs::call(ctx, name, a))
        .or_else(|| studio3d_follow::call(ctx, name, a))
        .or_else(|| studio3d_job::call(ctx, name, a))
        .or_else(|| studio3d_know::call(ctx, name, a))
        .or_else(|| studio3d_maker::call(ctx, name, a))
        .or_else(|| studio3d_plate::call(ctx, name, a))
        .or_else(|| studio3d_printers::call(ctx, name, a))
        .or_else(|| studio3d_prints::call(&ctx.data, name, a))
        .or_else(|| studio3d_ready::call(ctx, name, a))
        .or_else(|| studio3d_shelf::call(ctx, name, a))
        .unwrap_or_else(|| studio3d_settings::call(ctx, name, a))
}

fn own(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let v = |k: &str| at(a, k);
    let word = |k: &str| or_text(v(k));
    let desk = || Desk::new(ctx, v("desk"));
    let work = || Work::new(&desk()?, Arc::new(Line::default()));
    let none = Obj::new();
    let dict = |k: &str| v(k).as_object().unwrap_or(&none);
    let done = |r: Res<()>| r.map(|()| Value::Null);
    Some(match name.strip_prefix("chat.")? {
        "take" => Ok(line::take(&word("name"), v("seconds").as_f64().unwrap_or_default()).into()),
        "free" => {
            line::free(&word("name"));
            Ok(Value::Null)
        }
        "busy" => Ok(line::busy(&word("name")).into()),
        "turn" => desk().map(|d| room::turn_of(&d).into()),
        "start" => desk().and_then(|d| room::start(d, &Value::from(a.clone()))),
        "next" => room::next(&Value::from(a.clone())),
        "stop" => done(desk().and_then(|d| room::stop(&d))),
        "events" => desk().map(|d| room::made(&d).into()),
        "adjust" => desk().and_then(|d| room::by_hand(&d, |w| w.by_hand(dict("values")))),
        "open" => desk().and_then(|d| room::by_hand(&d, |w| w.open(&word("source"), dict("params")))),
        "facts" => desk()
            .and_then(|d| views::facts(&d, v("attachments"), v("at")))
            .map(Value::from),
        "attach" => attach::keep(Path::new(&word("root")), &word("name"), Path::new(&word("path"))),
        "attachment" => attach::find(Path::new(&word("root")), &word("aid"), v("inside").as_str()).map(|p| json!(p)),
        "card" => work().and_then(|w| w.card(v("info"))),
        "params" => work().and_then(|w| w.params(v("info"))).map(Value::from),
        "upload" => work().and_then(|w| w.upload(v("info"))).map(Value::from),
        "prepare" => work().and_then(|w| w.job("pipeline.prepare", v("ask").clone())),
        "guide" => work()
            .and_then(|w| tools::guide(&w, &word("engine"), v("topic").as_str()))
            .map(Value::from),
        "fits" => done(fits::fits(v("given"), v("schema"))),
        "look" => look::plate(ctx, &word("jpeg")),
        "look_read" => Ok(look::read(&word("said"))),
        _ => return None,
    })
}
