//! What the app knows about printing. The knowledge is plain JSON in docs/knowledge, so it can be read, corrected and
//! extended without touching code. This is only the reasoning: measure a model, find the rules that fit, rank the filament.
//!
//! There is no Python version. Without Rust, prints get the settings of their goal, as before.

mod advise;
mod choose;
mod facts;
mod guide;

use serde_json::Value;
use studio3d_spools::{
    Ctx, Res,
    known::known,
    py::{Obj, at},
};

/// The functions of know.py by name, with their arguments by name.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let v = |k: &str| at(a, k);
    Some(match name {
        "know.facts" => facts::of_file(v("path")),
        "know.advise" => advise::advise(ctx, a),
        "know.choose" => choose::choose(ctx, v("use"), v("printer"), v("need_g"), v("material"), v("model")),
        "know.pair" => guide::pair(ctx, v("a"), v("b")),
        "know.guide" => guide::guide(ctx),
        _ => return None,
    })
}

/// One file of the knowledge.
fn read(ctx: &Ctx, name: &str) -> Res {
    known(ctx, name)
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn has(v: &Value, s: &str) -> bool {
    list(v).any(|x| x == s)
}
