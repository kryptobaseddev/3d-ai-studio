//! Words and pictures on a finished model.
//!
//! The model someone starts from is kept in `_bases` under its own fingerprint, with how it was made beside it, so what is added can be
//! moved or taken off for as long as the result is kept.

use super::{files_in, printing, with_picture, word};
use crate::{
    Desk, Heads, Reply, Request, Said,
    agents::{Call, Out, picture},
    each, ending, file_name, gone, runtime, stem,
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use studio3d_designs::{list, origin};
use studio3d_job::{keep_laid, laid_out, slugify};
use studio3d_prints::origin::{digest, of};
use studio3d_spools::{
    Res,
    py::{Obj, at, or_text, round, truthy},
};
use studio3d_tools::Model;

const TOOL: &str = "add_to_model";

fn bases(desk: &Desk) -> Res<PathBuf> {
    let d = desk.out.join("_bases");
    fs::create_dir_all(&d)?;
    Ok(d)
}

/// The app's own copy of a model to add to. The same file always has the same name.
fn keep(desk: &Desk, path: &Path, made: Option<&Obj>) -> Res<String> {
    let name = format!("{}{}", &digest(path)?[..24], ending(&file_name(path)));
    let to = bases(desk)?.join(&name);
    if path != to && !to.exists() {
        let new = to.with_added_extension("new");
        fs::copy(path, &new)?;
        fs::rename(new, &to)?;
    }
    if laid_out(path) {
        keep_laid(&to)?;
    }
    if made.is_some_and(|m| !m.is_empty()) {
        origin::note(&to, made)?;
    }
    Ok(name)
}

fn base(desk: &Desk, name: &str) -> Res<PathBuf> {
    let known = name.split_once('.').is_some_and(|(id, end)| {
        id.len() == 24
            && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && ["stl", "3mf", "obj", "ply", "glb"].contains(&end)
    });
    let p = bases(desk)?.join(name);
    if known && p.is_file() {
        Ok(p)
    } else {
        gone("that model is gone. Open it again")
    }
}

fn opened(desk: &Desk, name: &str) -> Res<Arc<Model>> {
    studio3d_designs::open(&base(desk, name)?)
}

fn items(desk: &Desk, given: &Value) -> Res<Vec<Value>> {
    files_in(given, &|n| Ok(json!(desk.upload_path(n)?)))
}

/// Items as the page and agents see them: a picture by its name in the app.
fn named(desk: &Desk, items: &Value) -> Res<Vec<Value>> {
    let there = |x: &&Value| !truthy(&x["picture"]) || Path::new(&or_text(&x["picture"])).is_file();
    let there: Vec<Value> = each(items).filter(there).cloned().collect();
    files_in(&there.into(), &|p| {
        let path = Path::new(p);
        if path.parent() == Some(&desk.uploads) {
            return Ok(file_name(path).into());
        }
        let to = format!("added-{}{}", &digest(path)?[..12], ending(p));
        fs::copy(path, desk.uploads.join(&to))?;
        Ok(to.into())
    })
}

struct Start {
    base: String,
    name: String,
    items: Vec<Value>,
    color: Value,
    size: Value,
    notes: Vec<String>,
}

/// What someone picked, taken apart again if words or pictures were added to it before.
fn start(desk: &Desk, source: &str) -> Res<Start> {
    let found = origin::locate(&desk.out, source)?;
    let (mut made, mut path) = (found[0].as_object().cloned(), PathBuf::from(or_text(&found[1])));
    let mut name = or_text(&found[2]);
    let usual = list::tool(desk.ctx(), TOOL)?.and_then(|t| {
        let color = t.params.iter().find(|p| list::name_of(p) == "base_color")?;
        Some(at(color, "default").clone())
    });
    let (mut its, mut color) = (vec![], usual.unwrap_or_default());
    let d = made.as_ref().map(|m| at(m, "design").clone()).unwrap_or_default();
    let under = PathBuf::from(or_text(&d["params"]["model"]));
    if d["tool"] == TOOL && under.is_file() {
        its = named(desk, &d["params"]["items"])?;
        color = d["params"]["base_color"].clone();
        path = under;
        made = of(&path);
    }
    if let Some(job) = source.strip_prefix("print:") {
        let folder = desk.job_dir(job)?;
        let plan = desk.plan(job)?;
        let none = Obj::new();
        name = or_text(at(
            &studio3d_prints::about::read(&folder, plan.as_object().unwrap_or(&none)),
            "name",
        ));
    }
    let base = keep(desk, &path, made.as_ref())?;
    let m = opened(desk, &base)?;
    let size = studio3d_tools::centered(&m).2.map(|x| round(x, 1));
    Ok(Start {
        base,
        name,
        items: its,
        color,
        size: json!(size),
        notes: m.notes.clone(),
    })
}

/// The name without a number at its end.
fn plain(name: &str) -> &str {
    match name.rsplit_once('-') {
        Some((s, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => s,
        _ => name,
    }
}

/// Joins it all up. A print is made again with the choices it had; anything else becomes a new file.
fn finish(desk: &Desk, source: &str, base_: &str, its: &[Value], tint: &Value, new_file: bool) -> Res {
    let path = base(desk, base_)?;
    let job = source.strip_prefix("print:").filter(|_| !new_file);
    let _turn = desk.turn();
    let (made, up) = if its.is_empty() {
        // everything was taken off again
        let up = format!("plain-{base_}");
        for end in ["", ".as-is", ".origin"] {
            let from = path.with_file_name(format!("{base_}{end}"));
            if from.exists() {
                fs::copy(from, desk.uploads.join(format!("{up}{end}")))?;
            }
        }
        (json!({"warnings": [], "notes": [], "dir": null}), up)
    } else {
        let tools = desk.out.join("_tools");
        let was = or_text(&origin::locate(&desk.out, source)?[2]);
        let taken: HashSet<String> = [&desk.uploads, &tools]
            .into_iter()
            .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
            .map(|e| stem(&e.file_name().to_string_lossy()).to_string())
            .collect();
        let short = slugify(plain(&was));
        let name = (2..).map(|i| format!("{short}-{i}")).find(|n| !taken.contains(n));
        let params = json!({"model": path, "items": items(desk, &json!(its))?, "base_color": tint});
        let r = desk.ask(
            "core.make",
            json!({"tool_id": TOOL, "params": params, "out": tools, "name": name, "change": null, "look": false}),
        )?;
        let up = desk.ask("core.hand_over", json!({"folder": r["dir"], "uploads": desk.uploads}))?;
        (r, or_text(&up))
    };
    let mut out = json!({"upload": up, "dir": made["dir"], "warnings": made["warnings"], "notes": made["notes"]});
    if let Some(job) = job {
        let was = desk.plan(job)?;
        let a = &was["asked"];
        let yes = Value::Bool(true);
        out["plan"] = desk.prepare(json!({
            "path": desk.uploads.join(&up), "printer": was["printer"], "material": was["material"], "goal": was["goal"], "pull": a["pull"],
            "fins": a.get("fins").unwrap_or(&yes), "orient": a.get("orient").unwrap_or(&yes), "brand": a["brand"], "changes": was["changes"],
            "into": job, "saved": null, "one_color": false, "skip": null}))?;
        out["job"] = job.into();
    }
    Ok(out)
}

// ---- what the editor draws

type Shape = (String, (Vec<[f64; 3]>, Vec<[i64; 3]>));

/// Four bytes of length, a line of JSON, then every shape's corners (float32) and triangles (uint32).
fn pack(shapes: &[Shape], mut told: Value) -> Vec<u8> {
    let (mut body, mut index) = (vec![], Obj::new());
    for (name, (v, f)) in shapes {
        let first = body.len();
        body.extend(v.iter().flatten().flat_map(|x| (*x as f32).to_le_bytes()));
        let second = body.len();
        body.extend(f.iter().flatten().flat_map(|i| (*i as u32).to_le_bytes()));
        index.insert(name.clone(), json!([first, v.len(), second, f.len()]));
    }
    told["shapes"] = index.into();
    let mut head = told.to_string().into_bytes();
    head.resize(head.len().next_multiple_of(4), b' ');
    let mut out = (head.len() as u32).to_le_bytes().to_vec();
    out.extend(head);
    out.extend(body);
    out
}

fn look(desk: &Desk, d: &Value) -> Res<Reply> {
    let m = opened(desk, &or_text(&d["base"]))?;
    let read = |x: &Value| studio3d_tools::forms::item(x, "This").unwrap_or_else(Value::from);
    let its: Vec<Value> = items(desk, &d["items"])?.iter().map(read).collect();
    let fonts = desk.ctx().data.join("tools/data/fonts");
    let (told, shapes) = studio3d_tools::look(&m, &its, &fonts, truthy(&d["moving"]));
    let body = pack(&shapes, json!({"items": told}));
    Ok(Reply::Bytes(body, Heads::of("application/octet-stream")))
}

fn model(desk: &Desk, name: &str) -> Res<Reply> {
    let m = opened(desk, name)?;
    let (v, f, _) = studio3d_tools::centered(&m);
    let body = pack(&[("model".into(), (v.to_vec(), f.to_vec()))], json!({}));
    let heads = Heads::of("application/octet-stream").cache(crate::A_DAY);
    Ok(Reply::Bytes(body, heads))
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let desk = &r.desk;
    let d = || r.json();
    Some(match (asked, private) {
        ("POST /api/add/open", false) => d().and_then(|d| start(desk, &or_text(&d["from"]))).map(|s| {
            json!({"base": s.base, "name": s.name, "items": s.items, "color": s.color, "size_mm": s.size, "notes": s.notes}).into()
        }),
        ("GET /api/add/model", false) => model(desk, r.q("base")),
        ("POST /api/add/look", false) => d().and_then(|d| look(desk, &d)),
        ("POST /api/add/done", false) => d()
            .and_then(|d| {
                let its: Vec<Value> = each(&d["items"]).cloned().collect();
                let (from, base) = (or_text(&d["from"]), or_text(&d["base"]));
                finish(desk, &from, &base, &its, &d["color"], truthy(&d["new_file"]))
            })
            .map(|r| {
                let mut out = json!({"upload": r["upload"], "warnings": r["warnings"]});
                if !r["job"].is_null() {
                    out["job"] = r["job"].clone();
                }
                if let Some(dir) = r["dir"].as_str() {
                    out["made"] = file_name(dir).into(); // its folder in _tools, with every part and color
                }
                out.into()
            }),
        _ => return None,
    })
}

// ---- for agents

fn add(c: &Call, a: &Obj) -> Res<Out> {
    let (desk, model) = (&c.desk, word(a, "model", ""));
    let source = if model.contains(':') {
        model
    } else {
        format!("file:{model}")
    };
    let now = start(desk, &source)?;
    if at(a, "items").is_null() {
        return Ok(json!({"name": now.name, "items": now.items, "size_mm": now.size, "notes": now.notes}).into());
    }
    let given = files_in(at(a, "items"), &|n| Ok(json!(c.file(n)?)))?;
    let mut its = if truthy(at(a, "replace")) { vec![] } else { now.items };
    its.extend(named(desk, &given.into())?);
    let r = finish(desk, &source, &now.base, &its, &now.color, truthy(at(a, "new_file")))?;
    let dir = r["dir"].as_str().map(PathBuf::from);
    let shown = dir.as_ref().map(|d| d.join("preview.png"));
    if !r["job"].is_null() {
        let Out::Blocks(mut out) = printing::show(c, &r["plan"])? else {
            return runtime("there is nothing to show");
        };
        if let Some(p) = shown {
            out.push(picture(&p)?);
        }
        return Ok(Out::Blocks(out));
    }
    let up = or_text(&r["upload"]);
    let mut out =
        json!({"file": up, "warnings": r["warnings"], "notes": r["notes"], "next": "print_prepare with this file"});
    let Some(dir) = dir else {
        return Ok(out.into());
    };
    let link = |k: &str| c.link(&dir.join(format!("model.{k}")), &format!("{}.{k}", stem(&up)));
    out["links"] = json!({"stl": link("stl"), "3mf": link("3mf")});
    with_picture(&out, shown.as_deref())
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    (name == "model_add").then(|| add(c, a))
}
