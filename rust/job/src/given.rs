//! A print that was sliced somewhere else. It is kept and printed as it is: no turning, no fins, no settings.

use crate::{Ask, broken, folder::Folder, object};
use serde_json::json;
use std::fs;
use studio3d_ready::given;
use studio3d_spools::{
    Res,
    py::{Obj, at, int},
};

/// Everything an earlier print of that name may have left.
const STALE: [&str; 11] = [
    "ticket.json",
    "print.stl",
    "part.stl",
    "fins.stl",
    "print.glb",
    "plate.3mf",
    "preview.png",
    "bambu-settings.zip",
    "from-plate.json",
    "result.json",
    "camera.jpg",
];

/// A file with several plates and no `plate` gives only their numbers, and nothing is kept.
pub fn keep(ask: &mut Ask) -> Res<Obj> {
    let mut said = object(given::read(&ask.path, int(ask.get("plate")))?);
    let Some(plate) = at(&said, "plate").as_i64() else {
        return Ok(said);
    };
    if at(&said, "plates").as_array().is_some_and(|p| p.len() > 1) && !ask.yes("name") {
        // two plates of one file are two prints
        let name = studio3d_prints::about::first_name(&ask.path, None);
        ask.a.insert("name".into(), format!("{name} plate {plate}").into());
    }
    let tag = studio3d_settings::tag(ask.ctx, at(&said, "printer"))?;
    let dir = Folder::fresh(ask)?;
    dir.start(&ask.path, &STALE)?;
    let to = dir.file("print.gcode.3mf");
    let new = dir.file("print.gcode.3mf.new");
    fs::copy(&ask.path, &new)
        .and_then(|_| fs::rename(new, to))
        .map_err(broken)?;
    let mut files = object(json!({"sliced": "print.gcode.3mf"}));
    if said.shift_remove("picture") == Some(true.into())
        && let Some(png) = given::picture(&ask.path, plate)
    {
        fs::write(dir.file("preview.png"), png).map_err(broken)?;
        files.insert("preview".into(), "preview.png".into());
    }
    said.shift_remove("plates");
    let mut plan = object(json!({
        "job": dir.slug, "dir": dir.dir, "source": dir.first, "name": dir.said, "ready_sliced": true, "goal": "",
        "files": files, "notes": [], "issues": [],
    }));
    plan.extend(said);
    plan.insert("printer".into(), tag.into());
    dir.finish(&ask.path, &plan)?;
    Ok(plan)
}
