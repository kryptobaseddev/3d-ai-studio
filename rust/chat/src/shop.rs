//! The rest of the workshop, for the chat: ready-made designs, printers, filament and prints.
//!
//! Nothing here can start a print. `ask_to_print` leaves a ticket that only a signed-in person's button approves.

use crate::{
    attach, find,
    tools::Blocks,
    views,
    work::{Work, as_params, digest, picture, words},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};
use studio3d_designs::{list, origin};
use studio3d_job::{keep_laid, slugify};
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, at, or_text, repr, text, truthy},
};

/// Every one of them, for those who list the others.
pub const NAMES: [&str; 20] = [
    "plate",
    "plate_ready",
    "print_settings",
    "saved_settings",
    "find_design",
    "use_design",
    "save_template",
    "my_library",
    "find_models",
    "get_model",
    "my_printers",
    "printer",
    "set_slot",
    "my_filament",
    "filament_advice",
    "save_spool",
    "log_spool",
    "my_prints",
    "change_print",
    "ask_to_print",
];

/// What a tool needs its person to be allowed. Looking is always fine; the camera shows someone's home, so it isn't only looking.
pub fn needs(name: &str, a: &Value) -> Option<&'static str> {
    match name {
        "printer" if a["action"] == "status" => None,
        "saved_settings" if a["action"] == "list" => None,
        "saved_settings" => Some("settings"),
        "printer" | "ask_to_print" => Some("prints"),
        "set_slot" | "save_spool" | "log_spool" => Some("filament"),
        _ => None,
    }
}

fn some<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a[k].as_str().filter(|s| !s.is_empty())
}

fn each(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// Only these of it, those that say nothing left out.
fn only(x: &Value, keys: &[&str]) -> Obj {
    let known = keys.iter().filter_map(|k| Some(((*k).to_string(), x.get(*k)?.clone())));
    known.filter(|(_, v)| !v.is_null()).collect()
}

/// These of it, also when they are null.
fn all_of(x: &Value, keys: &[&str]) -> Obj {
    keys.iter().map(|k| ((*k).to_string(), x[*k].clone())).collect()
}

/// Without the serial numbers of spools and tags, which mean nothing to a conversation.
fn plain(x: Value) -> Value {
    const HIDDEN: [&str; 5] = ["uuid", "tag_uid", "tray_uuid", "key", "bambu_id"];
    match x {
        Value::Object(o) => {
            let kept = o.into_iter().filter(|(k, _)| !HIDDEN.contains(&k.as_str()));
            Value::Object(kept.map(|(k, v)| (k, plain(v))).collect())
        }
        Value::Array(all) => all.into_iter().map(plain).collect(),
        x => x,
    }
}

pub fn run(w: &Work, name: &str, a: &Value) -> Res<Blocks> {
    let one = |v: Value| vec![words(&v)];
    Ok(match name {
        "find_design" => one(find_design(w, a)?),
        "use_design" => return use_design(w, a),
        "save_template" => one(save_template(w, a)?),
        "find_models" => one(find::search(w, a)?),
        "get_model" => match find::fetch(w, a)? {
            Value::String(name) => return w.use_upload(&name, None),
            choose => one(choose),
        },
        "my_library" => one(my_library(w, a)?),
        "my_printers" => one(my_printers(w)?),
        "printer" => return use_printer(w, a),
        "set_slot" => {
            let mut b = a.clone();
            b["name"] = a["printer"].clone();
            one(w.ask("printer.set_filament", b)?)
        }
        "my_filament" => one(plain(spools(w, "list", a)?)),
        "filament_advice" => one(plain(advice(w, a)?)),
        "save_spool" => one(plain(spools(
            w,
            if some(a, "spool").is_some() { "update" } else { "add" },
            a,
        )?)),
        "log_spool" => {
            let what = match a["event"].as_str().unwrap_or_default() {
                "weighed" => "weigh",
                "used" => "use",
                "dried" => "dried",
                "finished" => "archive",
                "back" => "restore",
                "placed" => "place",
                _ => "take-out",
            };
            let mut b = a.clone();
            b.as_object_mut().map(|b| b.shift_remove("event"));
            one(plain(spools(w, what, &b)?))
        }
        "print_settings" => one(print_settings(w, a)?),
        "saved_settings" => one(saved_settings(w, a)?),
        "my_prints" => return my_prints(w, a),
        "change_print" => one(change_print(w, a)?),
        "plate" => return plate(w, a),
        "plate_ready" => one(plate_ready(w, a)?),
        "ask_to_print" => one(ask_to_print(w, a)?),
        _ => return no(format!("no tool called {name}")),
    })
}

fn spools(w: &Work, action: &str, d: &Value) -> Res {
    let empty = Obj::new();
    let got = studio3d_spools::web(&w.ctx, action, d.as_object().unwrap_or(&empty));
    let got = got.unwrap_or_else(|| no(format!("unknown action {action}")));
    got.map_err(|e| match e {
        Fail::Missing(what) => Fail::Value(format!("missing {what}")),
        e => e,
    })
}

// ---- ready-made designs

fn find_design(w: &Work, a: &Value) -> Res {
    if let Some(id) = some(a, "id") {
        return Ok(list::get(&w.ctx, &w.me, id)?.public());
    }
    let hits = list::find(&w.ctx, &w.me, &or_text(&a["words"]), None)?;
    let few: Vec<Obj> = hits
        .iter()
        .take(12)
        .map(|h| all_of(h, &["id", "name", "blurb"]))
        .collect();
    Ok(json!({"designs": few, "more": hits.len().saturating_sub(12)}))
}

fn use_design(w: &Work, a: &Value) -> Res<Blocks> {
    let id = or_text(&a["id"]);
    let t = list::get(&w.ctx, &w.me, &id)?;
    let now = w.info(None).map(|mut i| i["design"].take()).unwrap_or_default(); // there may be no model yet
    let before: Vec<String> = each(&now["params"]["items"])
        .map(|x| or_text(&x["picture"]))
        .filter(|p| !p.is_empty())
        .collect();
    let find = |v: &Value| {
        let name = text(v);
        if before.contains(&name) {
            Ok(json!(name))
        } else {
            Ok::<_, Fail>(json!(file(w, &name)?))
        }
    };
    let mut given = a["settings"].as_object().cloned().unwrap_or_default();
    for p in &t.params {
        let name = list::name_of(p);
        let Some(v) = given.get_mut(name).filter(|v| truthy(v)) else {
            continue;
        };
        if list::files_of(p).is_some() {
            *v = find(v)?;
        } else if list::kind_of(p) == "items" {
            for x in v.as_array_mut().into_iter().flatten().filter(|x| truthy(&x["picture"])) {
                x["picture"] = find(&x["picture"])?;
            }
        }
    }
    if now["tool"] == id.as_str() {
        let mut all = now["params"].as_object().cloned().unwrap_or_default();
        all.extend(given);
        given = all;
    }
    w.doing(format!("Making the {}", t.name.to_lowercase()));
    let r = w.make(&id, &given, None, Obj::new())?;
    if t.answers {
        Ok(vec![words(&r)])
    } else {
        w.show(&r, Obj::new())
    }
}

/// An attachment, or a copy of the model in this chat, so remaking never feeds on itself.
fn file(w: &Work, reference: &str) -> Res<PathBuf> {
    if reference != "current" {
        return attach::find(&w.desk.root, reference, None);
    }
    let now = w.info(None)?;
    let folder = w.dir.join("used");
    fs::create_dir_all(&folder)?;
    let keep = folder.join(format!("v{}.stl", text(&now["version"])));
    fs::copy(w.path(&now), &keep)?;
    Ok(keep)
}

fn save_template(w: &Work, a: &Value) -> Res {
    if truthy(&a["guide"]) {
        return Ok(json!({"guide": fs::read_to_string(w.ctx.data.join("templates/GUIDE.md"))?}));
    }
    let mut ask =
        json!({"name": or_text(&a["name"]), "blurb": or_text(&a["blurb"]), "keywords": "", "group": a["group"]});
    if truthy(&a["recipe"]) {
        ask["recipe"] = a["recipe"].clone();
        ask["params"] = a["params"].clone();
        return Ok(json!({"saved": w.ask("templates.save", ask)?}));
    }
    let now = w.info(None)?;
    let d = &now["design"];
    if truthy(d) {
        ask["base"] = d["tool"].clone();
        ask["values"] = d["params"].clone();
        ask["ask"] = a["ask"].clone();
    } else {
        let script = w.folder(&now).join("script.py");
        if !script.is_file() {
            return no(
                "this is a plain shape with no settings. Rebuild it with build_model and sliders first, or keep it as it is from the Library",
            );
        }
        if truthy(&now["engine"]) {
            return no(
                "a shape made in Sculta or Blender can't become a template with settings yet. The person can keep it as it is from the Library",
            );
        }
        let mut ps = as_params(&now["sliders"]);
        if let Some(asked) = a["ask"].as_array() {
            for p in &mut ps {
                let more = !asked.contains(at(p, "name"));
                p.insert("advanced".into(), more.into());
            }
        }
        ask["script"] = fs::read_to_string(script)?.into();
        ask["params"] = json!(ps);
    }
    Ok(json!({"saved": w.ask("templates.save", ask)?}))
}

/// A file's name as words.
fn title(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or_default();
    let said = crate::tools::stem(base).replace(['_', '-', '+'], " ");
    let said: String = said
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect();
    if said.is_empty() { "Model".into() } else { said }
}

fn my_library(w: &Work, a: &Value) -> Res {
    let who = &w.me.id;
    if let Some(keep) = some(a, "keep") {
        let from = if keep == "current" {
            format!("design:{}", w.desk.chat)
        } else {
            keep.into()
        };
        let found = origin::locate(w.out(), &from)?;
        let name = some(a, "name").map_or_else(|| title(&text(&found[2])), String::from);
        let ask = json!({"who": who, "creator": w.me.name, "path": found[1], "name": name, "folder": or_text(&a["collection"]),
                         "shared": false, "source": null, "made": found[0]});
        return Ok(json!({"kept": w.ask("shelf.add_model", ask)?}));
    }
    let facts = |d: &Value| {
        let mut out = only(d, &["id", "name", "note", "collection", "mine", "creator"]);
        out.retain(|_, v| *v != "");
        out.insert("size_mm".into(), d["about"]["size_mm"].clone());
        if truthy(&d["about"]["licence"]) {
            out.insert("license".into(), d["about"]["licence"]["plain"].clone());
        }
        out
    };
    if let Some(id) = some(a, "id") {
        let d = studio3d_shelf::get(&w.ctx, who, id, false)?;
        if d["kind"] != "model" {
            return no("that is a template: use find_design and use_design");
        }
        let used = w.ask(
            "shelf.use",
            json!({"who": who, "iid": id, "uploads": w.out().join("_uploads")}),
        )?;
        let mut out = facts(&d);
        out.insert("source".into(), format!("file:{}", or_text(&used)).into());
        return Ok(out.into());
    }
    let wanted = or_text(&a["words"]).to_lowercase();
    let all = studio3d_shelf::listing(&w.ctx, who)?;
    let hits: Vec<&Value> = each(&all)
        .filter(|d| d["kind"] == "model" && !truthy(&d["hide"]))
        .filter(|d| {
            let said = ["name", "note", "collection", "creator"]
                .map(|k| text(&d[k]))
                .join(" ")
                .to_lowercase();
            wanted.split_whitespace().all(|x| said.contains(x))
        })
        .collect();
    let few: Vec<Obj> = hits.iter().take(20).map(|d| facts(d)).collect();
    Ok(json!({"models": few, "more": hits.len().saturating_sub(20)}))
}

// ---- printers

pub fn my_printers(w: &Work) -> Res {
    let saved = w.ask("printer.list_printers", json!({}))?;
    if !truthy(&saved) {
        return Ok(
            json!({"printers": [], "note": "No printer is saved yet. The person adds it on the Printers screen."}),
        );
    }
    let ctx = &w.ctx;
    let look = |p: &Value| {
        let mut p = p.clone();
        match crate::call(ctx, "printer.summary", &all_of(&p, &["name"])) {
            Ok(s) => {
                p["state"] = s["state_text"].clone();
                p["now"] = s["text"].clone();
                p["filament"] = studio3d_printers::state::describe_filaments(&s).into();
                p["can_start_from_here"] = (p["allow_start"] == true && s["developer_mode"] != false).into();
            }
            Err(Fail::Value(why) | Fail::Missing(why)) => return no(why),
            Err(e) => {
                p["state"] = "Not answering".into();
                p["now"] = e.words().into();
            }
        }
        Ok(p)
    };
    let look = &look;
    let all: Res<Vec<Value>> = thread::scope(|t| {
        let going: Vec<_> = each(&saved).map(|p| t.spawn(move || look(p))).collect();
        let gone = |_| Err(Fail::Broken("a printer could not be asked".into()));
        going.into_iter().map(|g| g.join().unwrap_or_else(gone)).collect()
    });
    Ok(json!({"printers": all?}))
}

fn use_printer(w: &Work, a: &Value) -> Res<Blocks> {
    let (name, action) = (or_text(&a["name"]), or_text(&a["action"]));
    match action.as_str() {
        "status" => {
            let s = w.ask("printer.summary", json!({"name": name}))?;
            let keys = [
                "state",
                "text",
                "problems",
                "speed",
                "light",
                "nozzle_mm",
                "filaments",
                "filament_units",
            ];
            let mut now = Value::from(all_of(&s, &keys));
            let models = w.ask("printer.models", json!({"name": name}))?;
            if truthy(&models["objects"]) {
                now["models"] = models["objects"].clone();
            }
            return Ok(vec![words(&plain(now))]);
        }
        "camera" => {
            w.doing(format!("Looking at {name}"));
            let to = w.dir.join("camera.jpg");
            let got = w.ask("printer.read", json!({"name": name, "what": "camera", "save_path": to}))?;
            let path = PathBuf::from(or_text(&got["path"]));
            let url = w.seen(&fs::read(&path)?, "jpg")?;
            w.emit(json!({"type": "picture", "url": url, "text": format!("{name}'s camera")}));
            return Ok(vec![
                json!({"type": "text", "text": format!("{name}'s camera, just now")}),
                picture(&path)?,
            ]);
        }
        _ => {}
    }
    let ask = match action.as_str() {
        "resume" => Some(format!("Resume the print on {name}?")),
        "cancel" => Some(format!("Cancel the print on {name}? This can't be undone.")),
        "skip" => {
            let models = w.ask("printer.models", json!({"name": name}))?;
            let want: Vec<String> = text(&a["value"]).split(',').map(|x| x.trim().into()).collect();
            let named = each(&models["objects"]).filter(|o| want.contains(&text(&o["id"])));
            let named: Vec<String> = named.map(|o| or_text(&o["name"])).collect();
            Some(format!(
                "Stop printing {} on {name} and go on with the rest? This can't be undone.",
                if named.is_empty() {
                    "that model".into()
                } else {
                    named.join(" and ")
                }
            ))
        }
        "dry" if a["value"] != "stop" => Some(format!(
            "Dry filament on {name}? It heats to 65°C for 12 hours, so take any PLA out first."
        )),
        _ => None,
    };
    if let Some(ask) = ask {
        w.yes(
            &ask,
            &digest(&json!(["printer", name, action, a["value"]])),
            None,
            true,
            Obj::new(),
        )?;
    }
    Ok(vec![words(&w.ask(
        "printer.control",
        json!({"name": name, "action": action, "value": a["value"]}),
    )?)])
}

fn my_prints(w: &Work, a: &Value) -> Res<Blocks> {
    if let Some(job) = some(a, "job") {
        let mut p = views::plan(w.out(), job)?;
        for k in ["dir", "files"] {
            p.shift_remove(k);
        }
        let shown = w.out().join(job).join("preview.png");
        let mut out = vec![words(&p.into())];
        if shown.is_file() {
            out.push(picture(&shown)?);
        }
        return Ok(out);
    }
    let mut jobs = vec![];
    for e in fs::read_dir(w.out())? {
        let folder = e?.path();
        let file = folder.join("plan.json");
        let Some(p) = studio3d_prints::json_file(&file) else {
            continue; // not a print, or a damaged one
        };
        let when = fs::metadata(&file)?.modified()?;
        let mut d = studio3d_prints::about::read(&folder, &p);
        d.extend(all_of(
            &p.into(),
            &[
                "job", "printer", "material", "goal", "changes", "size_mm", "slice", "warnings", "notes",
            ],
        ));
        let waits = w.ask("printer.waiting", json!({"job_dir": folder}))?;
        d.insert("waiting_for_a_yes".into(), truthy(&waits).into());
        jobs.push((when, d));
    }
    jobs.sort_by_key(|x| std::cmp::Reverse(x.0));
    let few: Vec<Obj> = jobs.into_iter().take(8).map(|(_, d)| d).collect();
    Ok(vec![words(&json!({"jobs": few}))])
}

/// The model a print was made from. Older ones kept no copy: then the upload, or the shape that was made to print.
pub fn source_of(job: &Path, uploads: &Path) -> Res<PathBuf> {
    let plan = studio3d_prints::json_file(&job.join("plan.json")).unwrap_or_default();
    studio3d_prints::can_change(&plan)?;
    let model = |p: &Path| {
        let p = p.to_string_lossy().to_lowercase();
        studio3d_prints::EXTS.iter().any(|e| p.ends_with(e))
    };
    let all = fs::read_dir(job)?.flatten().map(|e| e.path());
    let kept = |p: &PathBuf| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("source."))
    };
    if let Some(p) = all.filter(|p| kept(p) && model(p)).min() {
        return Ok(p);
    }
    let source = or_text(at(&plan, "source"));
    if let Some(n) = Path::new(&source).file_name() {
        let old = uploads.join(n);
        if old.is_file() && model(&old) {
            return Ok(old);
        }
    }
    let made = job.join("print.stl");
    if !made.is_file() {
        return Err(Fail::NoFile("the model of this print is gone".into()));
    }
    if truthy(&at(&plan, "fins")["fins"])
        || each(at(&plan, "notes")).any(|n| n == "Kept the way it was designed to print.")
    {
        keep_laid(&made)?; // it already has its supports, or must not be turned
    }
    Ok(made)
}

fn change_print(w: &Work, a: &Value) -> Res {
    let job = or_text(&a["job"]);
    let p = Value::from(views::plan(w.out(), &job)?);
    let folder = w.out().join(&job);
    let given = |k: &str| !a[k].is_null();
    let new_shape = truthy(&a["new_shape"]);
    if given("name") || given("note") {
        let said = studio3d_prints::about::write(&folder, &a["name"], &a["note"])?;
        let more = [
            "printer", "material", "goal", "brand", "changes", "fins", "pull", "skip", "slicer",
        ];
        if !new_shape && !truthy(&a["reset"]) && !more.iter().any(|k| given(k)) {
            w.emit(json!({"type": "job", "job": job}));
            let mut out = Obj::from_iter([("job".into(), job.into())]);
            out.extend(said);
            return Ok(out.into());
        }
    }
    let asked = &p["asked"];
    let was = or_text(&p["printer"]).to_lowercase();
    let printer = some(a, "printer").map_or_else(|| was.clone(), String::from);
    let same = !given("material") || a["material"] == p["material"];
    let mut old = if truthy(&a["reset"]) {
        json!({})
    } else {
        p["changes"].clone()
    };
    if (!same || printer != was)
        && let Some(o) = old.as_object_mut()
    {
        o.shift_remove("filament"); // what suits one filament or printer can harm another
    }
    let material = if given("material") {
        &a["material"]
    } else {
        &p["material"]
    };
    let (path, check) = if new_shape {
        let now = w.info(None)?;
        let check = w.fit_to_print(&now, &json!(printer), material)?;
        (w.copy(&now)?, Some(check))
    } else {
        (source_of(&folder, &w.out().join("_uploads"))?, None)
    };
    w.doing("Making the print again");
    let mut changes = json!({});
    for k in ["process", "filament", "fins"] {
        let mut both = old[k].as_object().cloned().unwrap_or_default();
        both.extend(a["changes"][k].as_object().cloned().unwrap_or_default());
        changes[k] = both.into();
    }
    let or = |k: &str, usual: &Value| if truthy(&a[k]) { a[k].clone() } else { usual.clone() };
    let fins = if given("fins") {
        &a["fins"]
    } else {
        asked.get("fins").unwrap_or(&Value::Bool(true))
    };
    let brand = or("brand", if same { &asked["brand"] } else { &Value::Null });
    let ask = json!({"path": path, "printer": printer, "material": material, "goal": or("goal", &p["goal"]), "pull": or("pull", &asked["pull"]),
                     "fins": fins, "brand": brand, "into": job, "changes": changes, "skip": a["skip"], "slicer": a["slicer"], "saved": null, "one_color": false});
    let plan = w.job("pipeline.prepare", ask)?;
    w.made_ready(&plan, check, json!({}))
}

fn ask_to_print(w: &Work, a: &Value) -> Res {
    let job = or_text(&a["job"]);
    let folder = w.out().join(&job);
    if slugify(&job) != job || !folder.join("plan.json").is_file() {
        return no(format!(
            "there is no job called {}; my_prints lists them",
            repr(&a["job"])
        ));
    }
    if a["unit"].is_null() != a["slot"].is_null() {
        return no("give unit and slot together");
    }
    let slot = if a["slot"].is_null() {
        Value::Null
    } else {
        json!([a["unit"], a["slot"]])
    };
    let r = w.ask(
        "printer.request_start",
        json!({"name": a["printer"], "job_dir": folder, "slot": slot, "slots": a["slots"]}),
    )?;
    w.emit(
        json!({"type": "print", "job": job, "ticket": r["ticket"], "printer": a["printer"], "filament": r["filament"]}),
    );
    w.told(
        json!({"folder": folder, "ticket": r["ticket"]}),
        json!({"printer": a["printer"], "job": job}),
    );
    let mut out = only(&r, &["filament", "filaments", "warning"]);
    out.retain(|_, v| truthy(v));
    out.insert(
        "status".into(),
        "The person now sees a Print button. Nothing starts until they press it.".into(),
    );
    Ok(out.into())
}

// ---- the build plate

fn plate(w: &Work, a: &Value) -> Res<Blocks> {
    let (id, source) = (some(a, "id"), some(a, "source"));
    if id.is_some() == source.is_some() {
        return no("give the plate's id, or a source to start a new plate from");
    }
    let here = |s: &str| {
        if s == "current" {
            format!("design:{}", w.desk.chat)
        } else {
            s.into()
        }
    };
    let id = if let Some(s) = source {
        w.doing("Putting it on a plate");
        let printer = some(a, "printer").unwrap_or("h3c");
        or_text(
            &w.ask(
                "plate.start",
                json!({"out": w.out(), "source": here(s), "printer": printer, "name": null}),
            )?["id"],
        )
    } else {
        id.unwrap_or_default().to_string()
    };
    let mut ops = a["ops"].clone();
    let changes = truthy(&ops);
    if changes {
        w.doing("Changing the plate");
        for o in ops.as_array_mut().into_iter().flatten() {
            if let Some(s) = o["source"].as_str().map(here) {
                o["source"] = s.into();
            }
        }
        w.ask(
            "plate.change",
            json!({"out": w.out(), "id": id, "ops": ops, "rev": null}),
        )?;
    }
    let now = w.ask("plate.read", json!({"out": w.out(), "id": id}))?;
    let shown = w.ask("plate.picture", json!({"out": w.out(), "id": id, "close": true}))?;
    let shown = PathBuf::from(or_text(&shown));
    if source.is_some() || changes {
        let url = w.seen(&fs::read(&shown)?, "png")?;
        w.emit(json!({"type": "plate", "plate": id, "name": now["name"], "picture": url}));
    }
    Ok(vec![words(&now), picture(&shown)?])
}

fn plate_ready(w: &Work, a: &Value) -> Res {
    w.doing("Getting the plate ready to print");
    let s = w.ask(
        "plate._to_slice",
        json!({"out": w.out(), "id": a["id"], "changes": a["changes"]}),
    )?;
    let p = &s["plate"];
    let goal = some(a, "goal").unwrap_or("everyday");
    let ask = json!({"path": s["path"], "filaments": s["filaments"], "printer": or_text(&p["printer"]["model"]).to_lowercase(), "goal": goal,
                     "name": p["name"], "into": s["into"], "changes": s["changes"], "objects": s["objects"], "pull": null, "fins": true, "skip": null, "slicer": a["slicer"]});
    let plan = w.job("pipeline.prepare_plate", ask)?;
    w.ask("plate._sliced", json!({"out": w.out(), "p": p, "job": plan["job"]}))?;
    w.made_ready(&plan, None, json!({}))
}

// ---- filament

pub fn advice(w: &Work, a: &Value) -> Res {
    if let Some(mix) = a["mix"].as_array().filter(|m| !m.is_empty()) {
        let [one, two] = mix.as_slice() else {
            return no("mix takes two filaments");
        };
        return w.ask("know.pair", json!({"a": one, "b": two}));
    }
    if some(a, "use").is_none() {
        let known = studio3d_spools::known::known(&w.ctx, "materials")?;
        let uses: Obj = each(&known["uses"])
            .map(|u| (or_text(&u["id"]), u["label"].clone()))
            .collect();
        return Ok(json!({"uses": uses}));
    }
    let saved = w.ask("printer.list_printers", json!({}))?;
    let model = each(&saved)
        .find(|p| p["name"] == a["printer"])
        .map(|p| p["model"].clone());
    let mut ask = Value::from(all_of(a, &["use", "printer", "need_g", "material"]));
    ask["model"] = model.unwrap_or_default();
    w.ask("know.choose", ask)
}

// ---- print settings

fn print_settings(w: &Work, a: &Value) -> Res {
    let setup = all_of(a, &["printer", "material", "goal", "brand"]);
    let changes = &a["changes"];
    let mut r = if truthy(changes) {
        w.ask("options.check", json!({"s": setup, "changes": changes}))?
    } else {
        json!({})
    };
    let search = or_text(&a["search"]);
    if !search.is_empty() || !truthy(changes) {
        let ask = json!({"s": setup, "changes": changes, "every": false, "search": search, "kind": a["kind"]});
        let rows = w.ask("options.listing", ask)?;
        const KEEP: [&str; 10] = [
            "kind", "key", "name", "help", "value", "usual", "unit", "min", "max", "choices",
        ];
        r["settings"] = each(&rows).take(40).map(|x| Value::from(only(x, &KEEP))).collect();
        let more = each(&rows).count().saturating_sub(40);
        if more > 0 {
            r["more"] = format!("{more} more match; use narrower words").into();
        }
    }
    Ok(r)
}

fn saved_settings(w: &Work, a: &Value) -> Res {
    if a["action"] == "list" {
        let all = w.ask("options.saved", json!({}))?;
        let mut all: Vec<_> = all.as_object().cloned().unwrap_or_default().into_iter().collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        let one = |(n, s): (String, Value)| {
            let mut out = Obj::from_iter([("name".into(), n.into())]);
            let s = s.as_object().cloned().unwrap_or_default();
            out.extend(s.into_iter().filter(|(k, _)| k != "before" && k != "saved"));
            Value::from(out)
        };
        return Ok(json!({"saved": all.into_iter().map(one).collect::<Vec<_>>()}));
    }
    if some(a, "name").is_none() {
        return no("give the name");
    }
    if a["action"] == "undo" {
        return w.ask("options.undo", json!({"name": a["name"]}));
    }
    if some(a, "printer").is_none() || some(a, "material").is_none() {
        return no("saving needs the printer and the material");
    }
    let mut ask = Value::from(all_of(a, &["name", "printer", "material", "brand"]));
    ask["goal"] = some(a, "goal").unwrap_or("everyday").into();
    ask["changes"] = if truthy(&a["changes"]) {
        a["changes"].clone()
    } else {
        json!({})
    };
    w.ask("options.save", ask)
}
