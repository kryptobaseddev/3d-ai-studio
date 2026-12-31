//! Single questions for the comparison tests (examples/engine.rs), answered without a server. The app itself never uses this.

use crate::{
    App,
    features::{backups, report, spools, updates},
    prepared::{self, By},
};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};
use studio3d_spools::{Res, py::or_text};

fn said(r: Result<Value, String>) -> Res {
    r.map_err(studio3d_spools::Fail::Runtime)
}

/// Answers `name` with its values in order, in Python's own order.
pub fn probe(app: &Arc<App>, name: &str, given: &[Value]) -> Res {
    let v = |i: usize| given.get(i).unwrap_or(&Value::Null);
    let text = |i: usize| or_text(v(i));
    let desk = || {
        let rights: Vec<String> = crate::each(v(1)).map(or_text).collect();
        app.desk(&text(0), &rights.join(","), "", "")
    };
    Ok(match name {
        "report.look" => json!(report::look(&app.desk("main", "", "", "")?, &text(0), v(1) == true)),
        "report.details" => report::details(&desk()?),
        "prepared.clean" => json!(prepared::clean(&text(0))),
        "prepared.waiting" => prepared::waiting(Path::new(&text(0)))?,
        "prepared.delete" => json!(prepared::delete(Path::new(&text(0)), &text(1))?),
        "prepared.add" => {
            let (key, name) = (text(1), text(2));
            prepared::add(
                Path::new(&text(0)),
                &By { key: &key, name: &name },
                &text(3),
                v(4),
                v(5) == true,
            )?
        }
        "updates.newest" => said(updates::newest(&text(0)))?,
        "updates.is_newer" => json!(updates::is_newer(v(0), v(1))),
        "updates._ours" => json!(updates::ours(&app.ctx)),
        "updates._theirs" => said(updates::theirs(v(0)).map(Value::from))?,
        "backups.due" => {
            let at = text(0)
                .parse()
                .map_err(|_| studio3d_spools::Fail::Value("not a time".into()))?;
            json!(backups::due(at, v(1), v(2).as_f64().unwrap_or(0.0)))
        }
        "catalog.read_photo" => json!(spools::read_photo(&std::fs::read(text(0))?)?),
        "backups.still" => json!(backups::still(Path::new(&text(0)))?),
        _ => return studio3d_spools::no("no such question"),
    })
}
