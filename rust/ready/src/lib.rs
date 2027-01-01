//! Getting a model ready to print, one part at a time. What is still Python: docs/APP.md.

pub mod colors;
pub mod hull;
pub mod layers;
pub mod open;
pub mod orca;
pub mod plate;
pub mod program;
pub mod slice;
pub mod solid;
mod sources;
pub mod strength;
pub mod wrap;

use serde_json::{Value, json};
use std::path::Path;
use studio3d_spools::{
    Ctx, Res,
    py::{Obj, at, float, int, text},
};

/// Runs one function by its Python name (`harness/studio3d/easy`). None when it is not one of these.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let get = |k| at(a, k);
    let path = |k| text(get(k));
    let numbers = |v: &Value| -> Vec<f64> { v.as_array().into_iter().flatten().filter_map(float).collect() };
    Some(match name {
        "colors.several" => Ok(json!(plate::several(&path("path")))),
        "colors.clean" => colors::clean(get("color")).map(Value::from),
        "colors.far" => colors::far(get("a"), get("b")).map(Value::from),
        "colors.room" => {
            let boxes: Vec<Vec<f64>> = get("boxes").as_array().into_iter().flatten().map(numbers).collect();
            let gap = float(get("gap")).unwrap_or(6.0);
            colors::room(&boxes, &numbers(get("bed")), &numbers(get("size")), gap).map(|r| json!(r))
        }
        "colors.tower_in" => colors::tower_in(Path::new(&path("path"))),
        "sources.recent_downloads" => {
            let days = float(get("days")).unwrap_or(14.0);
            let most = int(get("limit")).and_then(|n| usize::try_from(n).ok()).unwrap_or(12);
            Ok(sources::recent_downloads(get("folder").as_str(), days, most))
        }
        _ => return slice::call(ctx, name, a),
    })
}
