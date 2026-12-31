//! Models made outside the app, by an agent or `studio3d gen-script`, ready to print.

use super::{with_paths, with_picture, word};
use crate::{
    Desk, Heads, Reply, Request, Said,
    agents::{Call, Out},
    file_name, json_file, need,
};
use serde_json::{Value, json};
use std::{fs, path::Path};
use studio3d_designs::list;
use studio3d_prints::designs::{self, find, thumb};
use studio3d_spools::{
    Fail, Res,
    py::{Obj, or_text, truthy},
};

/// What helps to pick one: how big and heavy it is, how long it prints, its colors and settings. Only what is known.
fn facts(d: &Path) -> Option<Obj> {
    let read = |n: &str| json_file(&d.join(n)).unwrap_or_default();
    let (made, rep, spec, info) = (
        read("design.json"),
        read("report.json"),
        read("spec.json"),
        read("info.json"),
    );
    let (m, cut) = (&rep["metrics"], &rep["dimensions"]["D2_slicer_pass"]);
    let first = |all: &[&Value]| all.iter().find(|v| truthy(v)).map_or(Value::Null, |v| (*v).clone());
    let mut settings = first(&[&made["params"], &spec["parameters"]]);
    if let Some(s) = settings.as_object_mut() {
        s.retain(|_, v| !v.as_str().is_some_and(|v| v.starts_with('/')));
    }
    let mut colors: Vec<Value> = vec![];
    for p in crate::each(&made["parts"]) {
        if !colors.contains(&p["color"]) {
            colors.push(p["color"].clone());
        }
    }
    let one: Vec<&Value> = [&spec["color"]].into_iter().filter(|c| truthy(c)).collect();
    let all = json!({
        "name": first(&[&made["name"], &spec["name"], &info["name"]]), "tool": made["tool"], "settings": settings,
        "size_mm": first(&[&made["size_mm"], &m["bbox_mm"], &info["check"]["size_mm"]]),
        "colors": first(&[&json!(colors), &spec["palette"], &json!(one)]),
        "grams": first(&[&cut["filament_g"], &m["est_mass_g_solid"]]), "print_time": cut["print_time"]});
    let Value::Object(mut all) = all else {
        return None;
    };
    all.retain(|_, v| truthy(v));
    Some(all)
}

fn hand_over(desk: &Desk, name: &str) -> Res<String> {
    let d = find(&desk.prints(), name)?;
    if d.join("design.json").is_file() {
        return studio3d_designs::make::hand_over(&d, &desk.uploads);
    }
    fs::copy(d.join("model.stl"), desk.uploads.join(format!("{name}.stl")))?;
    Ok(format!("{name}.stl"))
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let desk = &r.desk;
    Some(match (asked, private) {
        ("GET /api/designs", false) => Ok(json!({"designs": designs::all(&desk.prints())}).into()),
        ("GET /api/designs/picture", false) => find(&desk.prints(), r.q("id"))
            .and_then(|d| designs::picture(&d))
            .map(|p| Reply::File(p, Heads::of("image/png"))),
        ("POST /api/designs/use", false) => r
            .json()
            .and_then(|d| Ok(json!({"upload": hand_over(desk, &or_text(need(&d, "id")?))?}).into())),
        _ => return None,
    })
}

fn get(c: &Call, name: &str) -> Res<Out> {
    let desk = &c.desk;
    let d = find(&desk.prints(), name)?;
    let (ready, issues) = designs::report(&d).unwrap_or_default();
    let all: Vec<_> = ["model.stl", "model.3mf", "model.glb", "model.step"]
        .map(|n| (n, d.join(n), format!("{name}-{n}")))
        .into();
    let mut out = json!({"design": name, "ready": ready, "issues": if issues.is_null() { json!([]) } else { issues },
                         "file": hand_over(desk, name)?, "links": c.links(&all)});
    if let Some(made) = json_file(&d.join("design.json")) {
        let params = match list::get(desk.ctx(), &desk.me()?, &or_text(&made["tool"])) {
            Ok(t) => {
                // paths on the app's computer stay here
                let hide: Vec<&str> = t
                    .params
                    .iter()
                    .filter(|p| list::files_of(p).is_some())
                    .map(list::name_of)
                    .collect();
                let mut p = made["params"].as_object().cloned().unwrap_or_default();
                p.retain(|k, _| !hide.contains(&k.as_str()));
                with_paths(&t, &p, &|n| Ok(file_name(n).into()))?
            }
            Err(Fail::Value(_)) => Obj::new(), // its template is gone
            Err(e) => return Err(e),
        };
        out["tool"] = made["tool"].clone();
        out["params"] = params.into();
        out["size_mm"] = made["size_mm"].clone();
    }
    with_picture(&out, thumb(&d).as_deref())
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    Some(match name {
        "designs_list" => Ok(json!({"designs": designs::with_more(&c.desk.prints(), &facts)}).into()),
        "design_get" => get(c, &word(a, "design", "")),
        _ => return None,
    })
}
