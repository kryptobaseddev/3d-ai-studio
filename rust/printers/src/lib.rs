//! The connection to a printer. How it all fits: docs/APP.md.

pub mod camera;
mod controls;
pub mod discover;
pub mod files;
pub mod ftp;
mod keep;
pub mod link;
pub mod notices;
pub mod report;
pub mod saved;
pub mod state;
pub mod storage;
mod tickets;
pub mod tls;
pub mod video;
mod words;

use serde_json::json;
use std::time::Duration;
use studio3d_spools::{
    Ctx, Fail, Res,
    py::{self, Obj},
};

/// Runs one function by its Python name (`harness/studio3d/bambu`). None when it is not one of these.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    if let Some(name) = name.strip_prefix("printer.") {
        return saved::Printers::of(ctx).call(name, a);
    }
    let get = |k| py::at(a, k);
    let secs = |k| Duration::from_secs_f64(py::float(get(k)).unwrap_or(0.0).clamp(0.0, 60.0));
    Some(Ok(match name {
        "notices.step" => notices::step(get("was"), get("s"), py::float(get("now")).unwrap_or(0.0)),
        "notices.news" => notices::news(get("was"), get("known"), get("notice"), get("s")),
        "notices.more" => {
            let number = |k| py::float(get(k)).unwrap_or(0.0);
            notices::more(get("was"), get("s"), number("now"), number("away"))
        }
        "state.merge" => {
            let mut old = get("old").clone();
            state::merge(&mut old, get("new").clone());
            old
        }
        "state.summary" => state::summary(get("p"), get("serial").as_str()),
        "state.describe_filaments" => state::describe_filaments(get("s")).into(),
        "state.print_slot" => {
            let (flat, pair) = state::print_slot(get("f"));
            json!([[flat], [pair]])
        }
        "discover.identify" => {
            let port = py::int(get("port")).and_then(|p| u16::try_from(p).ok());
            let host = py::text(get("host"));
            json!(port.and_then(|p| discover::identify(&host, p, secs("timeout"), secs("reach"))))
        }
        "discover.at" => return Some(discover::at(&py::text(get("host")))),
        "discover.find" => {
            let hints: Vec<String> = get("hints").as_array().into_iter().flatten().map(py::text).collect();
            discover::find(&hints)
        }
        "discover.parse" => match get("data").as_str() {
            Some(d) => json!(discover::parse(d.as_bytes(), &py::text(get("sender")))),
            None => return Some(Err(Fail::Value("bad request".into()))),
        },
        _ => return None,
    }))
}
