//! What the app knows: rules, references, styles, examples, and what is installed on this computer.

use crate::{
    place::{program, read, root, studio, words},
    profiles, slicers,
};
use serde_json::{Value, json};
use std::fs;
use studio3d_ready::{slice::version, solid::Solid};
use studio3d_shape::kernel::Body;
use studio3d_spools::{Ctx, Res, no, py::Obj};

fn data(ctx: &Ctx, name: &str) -> Res<Obj> {
    let all = read(&ctx.data.join("data").join(name))?;
    Ok(all.as_object().cloned().unwrap_or_default())
}

pub fn kb(ctx: &Ctx, query: Option<&str>, most: usize) -> Res {
    let Some(query) = query else {
        return no("what do you want to look up? For example: studio3d kb 'overhang limit and supports'");
    };
    let hits = studio3d_know::search(ctx, query, most)?;
    Ok(json!({"query": query, "n": hits.as_array().map_or(0, Vec::len), "hits": hits}))
}

fn styles(ctx: &Ctx) -> Res<Obj> {
    let all = data(ctx, "styles.json")?;
    Ok(all
        .get("styles")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default())
}

fn style_of(all: &Obj, name: &str) -> Option<Value> {
    let key = name.trim().to_lowercase().replace('-', "_");
    let key = match key.as_str() {
        "clean" | "stylized" => "stylized_clean",
        "lowpoly" => "low_poly",
        "cartoon" => "cartoonish",
        "realism" => "realistic",
        k => k,
    };
    let mut out = Obj::from_iter([("name".into(), key.into())]);
    out.extend(all.get(key)?.as_object()?.clone());
    Some(out.into())
}

pub fn style(ctx: &Ctx, name: Option<&str>) -> Res {
    let all = styles(ctx)?;
    let names: Vec<&String> = all.keys().collect();
    match name {
        None => Ok(json!({"styles": names})),
        Some(n) => match style_of(&all, n) {
            Some(s) => Ok(json!({"style": s})),
            None => no(format!("no style {n:?}; there are {}", list(&names))),
        },
    }
}

fn list(names: &[&String]) -> String {
    names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", ")
}

/// How a subject is built: what makes it recognizable, its proportions and a recipe, with the style's numbers.
pub fn reference(ctx: &Ctx, subject: Option<&str>, style: &str) -> Res {
    let mut all = data(ctx, "reference_library.json")?;
    let about = all.shift_remove("_meta").unwrap_or_default();
    all.retain(|k, _| !k.starts_with('_'));
    let names: Vec<&String> = all.keys().collect();
    let Some(subject) = subject else {
        return Ok(json!({"subjects": names}));
    };
    let s = subject.trim().to_lowercase();
    let first = |k: &String| {
        let plain = k.replace('_', " ");
        s.contains(&plain) || (!s.is_empty() && plain.contains(&s))
    };
    let one = |x: &str| x.trim_end_matches('s').to_string();
    let found = names
        .iter()
        .find(|k| first(k))
        .or_else(|| names.iter().find(|k| s.contains(&one(k)) || one(&s) == ***k));
    let Some(key) = found else {
        return no(format!("no reference for {subject:?}; there are {}", list(&names)));
    };
    let mut said = Obj::from_iter([("subject".into(), json!(key))]);
    said.extend(all[*key].as_object().cloned().unwrap_or_default());
    let style = style_of(&styles(ctx)?, style);
    Ok(
        json!({"brief": {"subject": subject, "style": style.as_ref().map(|s| &s["name"]), "reference": said, "style_params": style,
                        "method": about["universal_method"], "eye_rule": about["eye_rule"], "print_constraints": about["print_constraints"],
                        "have_reference": true}}),
    )
}

pub fn examples(show: Option<&str>) -> Res {
    let dir = root().unwrap_or_default().join("examples");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".py"))
        .collect();
    names.sort();
    match show {
        None => Ok(json!({"examples_dir": dir, "examples": names})),
        Some(n) => match names.iter().find(|x| *x == n || x.strip_suffix(".py") == Some(n)) {
            Some(n) => Ok(json!({"name": n, "source": fs::read_to_string(dir.join(n))?})),
            None => no(format!("no example {n:?}; there are {}", names.join(", "))),
        },
    }
}

/// Cuts one block out of another, as every design does.
fn cuts() -> bool {
    let block = |by: f64| {
        let points = (0..8)
            .map(|i| [i & 1, i >> 1 & 1, i >> 2].map(|b| f64::from(b) * 10.0 + by))
            .collect();
        let faces = [
            [0, 2, 1],
            [1, 2, 3],
            [4, 5, 6],
            [5, 7, 6],
            [0, 1, 4],
            [1, 5, 4],
            [2, 6, 3],
            [3, 6, 7],
            [0, 4, 2],
            [2, 4, 6],
            [1, 3, 5],
            [3, 7, 5],
        ];
        Body::of(&Solid {
            points,
            faces: faces.into(),
        })
    };
    let (Some(a), Some(b)) = (block(0.0), block(5.0)) else {
        return false;
    };
    (a.without(&b).volume() - 875.0).abs() < 0.01
}

pub fn doctor(ctx: &Ctx) -> Value {
    let cuts = cuts();
    let there = |ok: bool, no: &str| if ok { "ok".to_string() } else { no.to_string() };
    let slicer = match (studio(ctx), slicers::other()) {
        (Some(_), _) => "Bambu Studio".into(),
        (None, Some(s)) => s.kind.to_string(),
        (None, None) => "none, so nothing can be sliced here".into(),
    };
    let own = profiles::active(ctx).map_or("none".into(), |p| {
        format!("{} ({} {})", words(&p["name"]), words(&p["make"]), words(&p["model"]))
    });
    let script = studio3d_designs::script::run(ctx, "result = cube(1)", &json!({}), 20.0, 10);
    let checks = json!({
        "engine": env!("CARGO_PKG_VERSION"),
        "cutting": there(cuts, "BROKEN"),
        "slicer": slicer,
        "node": there(program(&["node"]).is_some(), "missing, so snap-off supports can't be drawn"),
        "scripts": script.map_or_else(|e| e.words().to_string(), |_| "ok".into()),
        "settings": ctx.config,
        "active_profile": own,
        "printers": profiles::find(ctx, "").map_or(0, |p| p.len()),
        "references": data(ctx, "reference_library.json").map_or(0, |r| r.keys().filter(|k| !k.starts_with('_')).count()),
        "styles": styles(ctx).map_or(0, |s| s.len()),
    });
    json!({"checks": checks, "ok": cuts})
}

pub fn slicer(ctx: &Ctx, profiles: bool) -> Res {
    if let Some(at) = studio(ctx) {
        let orca = studio3d_maker::orca::status(ctx)?;
        return Ok(
            json!({"slicer": "bambustudio", "at": at, "version": version(&at), "profiles": ctx.bambu, "orcaslicer": orca}),
        );
    }
    match slicers::other() {
        Some(s) if profiles => Ok(json!({"slicer": s.kind, "profiles": slicers::settings_of(&s)})),
        Some(s) => Ok(json!({"slicer": s.kind, "at": s.name, "profiles": slicers::settings_of(&s)})),
        None => no("there is no slicer here. Install Bambu Studio, or name another slicer in STUDIO3D_SLICER"),
    }
}
