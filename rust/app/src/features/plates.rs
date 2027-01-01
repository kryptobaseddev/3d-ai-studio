//! The build plate: arranging, painting and cutting models before a print. The work is in rust/plate.

use super::word;
use crate::{
    Desk, Heads, Reply, Request, Said,
    agents::{Call, Out, picture, words},
    each, need, some,
};
use serde_json::{Value, json};
use std::path::Path;
use studio3d_plate::Desk as Plates;
use studio3d_spools::{
    Res, no,
    py::{Obj, at, or_text, truthy},
};

fn plates(desk: &Desk) -> Res<Plates<'_>> {
    Ok(Plates {
        ctx: desk.ctx(),
        me: desk.me()?,
        out: desk.out.clone(),
    })
}

/// A step of the plate by its name.
fn ask(desk: &Desk, what: &str, mut a: Value) -> Res {
    a["out"] = json!(desk.out);
    desk.ask(&format!("plate.{what}"), a)
}

/// Slices the plate and puts it in My prints. Never prints.
fn ready(desk: &Desk, id: &str, goal: &str, changes: &Value, slicer: &Value) -> Res {
    let s = ask(desk, "_to_slice", json!({"id": id, "changes": changes}))?;
    let p = &s["plate"];
    // made before: what was chosen for it then still holds
    let mut chosen = s["changes"].clone();
    if changes.is_null()
        && let Some(job) = s["into"].as_str()
    {
        chosen = desk.plan(job)?["changes"].clone();
    }
    let plan = {
        let _turn = desk.turn();
        desk.prepare_plate(json!({
            "path": s["path"], "filaments": s["filaments"], "printer": or_text(&p["printer"]["model"]).to_lowercase(), "goal": goal,
            "name": p["name"], "into": s["into"], "changes": chosen, "objects": s["objects"], "pull": null, "fins": true, "skip": null, "slicer": slicer}))?
    };
    ask(desk, "_sliced", json!({"p": p, "job": plan["job"]}))?;
    Ok(plan)
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    if private || !r.path.starts_with("/api/plates") {
        return None;
    }
    let desk = &r.desk;
    let d = || r.json();
    let done: Res = match asked {
        "GET /api/plates/file" => {
            let heads = Heads::of("application/octet-stream").cache("private, max-age=31536000, immutable");
            let path = plates(desk).and_then(|p| p.file_of(r.q("key"), r.q("end")));
            return Some(path.map(|p| Reply::File(p, heads)));
        }
        "GET /api/plates" => ask(desk, "every", json!({})).map(|p| json!({"plates": p})),
        "GET /api/plates/one" => ask(desk, "shown", json!({"id": r.q("id")})),
        "POST /api/plates/start" => d().and_then(|d| {
            let printer = some(&d, "printer").unwrap_or("h3c");
            ask(
                desk,
                "start",
                json!({"source": d["source"], "printer": printer, "name": d["name"]}),
            )
        }),
        "POST /api/plates/paint" => plates(desk).and_then(|p| {
            let text: String = r
                .body
                .iter()
                .map(|b| if b.is_ascii() { char::from(*b) } else { '\u{fffd}' })
                .collect();
            Ok(json!({"key": p.keep_paint(&text)?}))
        }),
        "POST /api/plates/save" => d().and_then(|d| {
            let new = json!({"id": need(&d, "id")?, "rev": need(&d, "rev")?, "new": need(&d, "plate")?});
            Ok(json!({"rev": ask(desk, "put", new)?["rev"]}))
        }),
        "POST /api/plates/change" => d().and_then(|d| {
            ask(
                desk,
                "change",
                json!({"id": need(&d, "id")?, "ops": need(&d, "ops")?, "rev": d["rev"]}),
            )
        }),
        "POST /api/plates/upload" => d().and_then(|d| {
            let up = ask(
                desk,
                "as_upload",
                json!({"id": need(&d, "id")?, "object": need(&d, "object")?}),
            )?;
            Ok(json!({"upload": up}))
        }),
        "POST /api/plates/ready" => d().and_then(|d| {
            let goal = some(&d, "goal").unwrap_or("everyday");
            Ok(json!({"job": ready(desk, &or_text(need(&d, "id")?), goal, &d["changes"], &d["slicer"])?["job"]}))
        }),
        "POST /api/plates/delete" => d().and_then(|d| {
            ask(desk, "delete", json!({"id": need(&d, "id")?}))?;
            Ok(json!({"deleted": true}))
        }),
        _ => return None,
    };
    Some(done.map(Into::into))
}

fn show(c: &Call, id: &str) -> Res<Out> {
    let mut now = ask(&c.desk, "read", json!({"id": id}))?;
    now["page"] = c.page(&format!("/plate/{id}")).into();
    let shown = or_text(&ask(&c.desk, "picture", json!({"id": id}))?);
    Ok(Out::Blocks(vec![words(&now), picture(Path::new(&shown))?]))
}

fn change(c: &Call, a: &Obj) -> Res<Out> {
    let (id, source) = (word(a, "id", ""), word(a, "source", ""));
    if id.is_empty() == source.is_empty() {
        return no("give the plate's id, or a source to start a new plate from");
    }
    let id = if source.is_empty() {
        id
    } else {
        let new = json!({"source": source, "printer": word(a, "printer", "h3c"), "name": null});
        or_text(&ask(&c.desk, "start", new)?["id"])
    };
    if truthy(at(a, "ops")) {
        ask(&c.desk, "change", json!({"id": id, "ops": at(a, "ops"), "rev": null}))?;
    }
    show(c, &id)
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    Some(match name {
        "plate_list" => ask(&c.desk, "every", json!({}))
            .map(|all| json!({"plates": each(&all).take(40).collect::<Vec<_>>()}).into()),
        "plate_get" => show(c, &word(a, "id", "")),
        "plate_change" => change(c, a),
        "plate_ready" => ready(
            &c.desk,
            &word(a, "id", ""),
            &word(a, "goal", "everyday"),
            at(a, "changes"),
            at(a, "slicer"),
        )
        .map(|mut p| {
            if let Some(p) = p.as_object_mut() {
                p.shift_remove("dir");
                p.shift_remove("files");
            }
            p["page"] = c.page(&format!("/prints/{}", or_text(&p["job"]))).into();
            p.into()
        }),
        _ => return None,
    })
}
