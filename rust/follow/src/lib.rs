//! Follows the printers while the app runs, and keeps the notices that still have to be sent. How it all fits: docs/APP.md.

mod follow;
mod told;

use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
use studio3d_spools::{
    Ctx, Res, journal,
    py::{Obj, at, float, text},
};

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Runs one function by its Python name (`harness/studio3d/notices.py`, `spools/track.py`). None when it is not one of these.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    if let Some(name) = name.strip_prefix("notices.") {
        return told::call(ctx, name, a);
    }
    let get = |k| at(a, k);
    let none = Obj::new();
    let raw = get("raw").as_object().unwrap_or(&none);
    let away = || float(get("away")).unwrap_or(0.0);
    let name_ = text(get("name"));
    Some(match name {
        "track._look" => {
            let mut lines = follow::Lines::default();
            let r = follow::look(ctx, &name_, raw, get("now"), away(), &mut lines);
            // what it had to say counts also when it failed
            let wrong = r.err().map(|e| json!([journal::kind(&e), e.words()]));
            Ok(json!([lines.into_value(), wrong]))
        }
        "track._counted" => follow::counted(ctx, &name_, raw, get("now").clone()),
        "track._watch" => Ok(follow::watch(ctx, &name_, away())),
        "track._unwatch" => {
            follow::unwatch(&name_);
            Ok(Value::Null)
        }
        _ => return None,
    })
}
