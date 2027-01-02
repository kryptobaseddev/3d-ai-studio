//! The chat: words, photos and sliders to a printable model. The work is in the chat crate; the conversation is in the web server.
//!
//! What spends money or sets a key is asked for by a signed-in person's page only, so nothing a model steers may reach it.

use super::word;
use crate::{
    Desk, Heads, Parts, Reply, Request, Said,
    agents::{Call, Out, words},
    each, ending, file_name, gone, hex, json_file, kind_of, need, now, some,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, UNIX_EPOCH},
};
use studio3d_chat::{
    attach,
    line::Turn,
    room, shape,
    work::{self, Work},
};
use studio3d_designs::{Draft, list, origin};
use studio3d_find::attach as incoming;
use studio3d_job::slugify;
use studio3d_maker::{asks, blender, engines, keys};
use studio3d_spools::{
    Ctx, Fail, Res, journal, no,
    py::{Obj, at, or_text, text, truthy},
};

/// Seconds between signs of life while a tool works.
const QUIET: Duration = Duration::from_secs(15);
/// In a project's folder when an agent made it, so My Prints can show it.
const MARK: &str = "agent.json";

/// A chat there is.
fn chat(desk: &Desk, id: &str) -> Res<work::Desk> {
    if !work::is_chat(id) || !desk.maker().join(id).is_dir() {
        return no("unknown chat");
    }
    work::Desk::new(desk.ctx(), &desk.chat(id))
}

fn new(desk: &Desk) -> Res<work::Desk> {
    let id = hex(6);
    fs::create_dir_all(desk.maker().join(&id))?;
    chat(desk, &id)
}

/// The chat's guide and its tools, as the web server gives them to Claude.
fn toolbox(ctx: &Ctx) -> Res {
    let d = chat_data(ctx)?;
    let brand = crate::agents::brand(ctx);
    let root = ctx.data.ancestors().nth(2).unwrap_or(&ctx.data);
    let guide = fs::read_to_string(root.join("registry/skills/cad-authoring/SKILL.md"))?;
    let guide = guide
        .strip_prefix("---\n")
        .and_then(|g| g.split_once("\n---\n"))
        .map_or(guide.as_str(), |(_, g)| g);
    let guide = guide.split("## Always look before you ship").next().unwrap_or_default();
    let system = or_text(&d["system"]).replace("{app}", &brand) + guide;
    Ok(json!({"system": system, "tools": d["tools"]}))
}

fn chat_data(ctx: &Ctx) -> Res {
    json_file(&ctx.data.join("maker/chat.json")).map_or_else(|| crate::runtime("the chat's own files are missing"), Ok)
}

// ---- for the page

/// v3/model.glb, or a picture the chat kept.
fn is_file(name: &str) -> bool {
    let shown = ["model.stl", "model.glb", "color.3mf", "preview.png", "views.png"];
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let hash = |s: &str| s.len() == 40 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    match name.split_once('/') {
        Some(("seen", n)) => n
            .rsplit_once('.')
            .is_some_and(|(h, e)| hash(h) && ["png", "jpg", "webp"].contains(&e)),
        Some((v, n)) => v.strip_prefix('v').is_some_and(digits) && shown.contains(&n),
        None => false,
    }
}

fn file(r: &Request) -> Res<Reply> {
    let (desk, id) = (&r.desk, r.q("attachment"));
    let path = if id.is_empty() {
        if !is_file(r.q("name")) {
            return gone("not found");
        }
        chat(desk, r.q("chat"))?.dir().join(r.q("name"))
    } else {
        let p = attach::find(&desk.maker(), id, None)?;
        if ending(&file_name(&p)) != ".jpg" {
            return gone("not a picture");
        }
        p
    };
    if !path.is_file() {
        return gone("not found");
    }
    let name = file_name(&path);
    let h = Heads::of(kind_of(&name));
    let save = [".stl", ".3mf"].contains(&ending(&name).as_str());
    Ok(Reply::File(path, if save { h.save(name) } else { h }))
}

/// Every chat's model: its name, its newest picture, when it was made, and whether another agent made it. One that can't be read
/// must not hide the others.
fn models(desk: &Desk) -> Value {
    let mut out = json!({});
    for id in projects(desk) {
        let one = || {
            let w = Work::with(&chat(desk, &id)?)?;
            let info = w.info(None)?;
            let at = w.path(&info).metadata()?.modified()?.duration_since(UNIX_EPOCH);
            Ok::<_, Fail>(
                json!({"name": info["name"], "preview": format!("/api/maker/file?chat={id}&name=v{}/preview.png", text(&info["version"])),
                    "at": at.unwrap_or_default().as_secs_f64(), "agent": w.dir.join(MARK).exists()}),
            )
        };
        if let Ok(m) = one() {
            out[&id] = m;
        }
    }
    out
}

fn projects(desk: &Desk) -> Vec<String> {
    let all = fs::read_dir(desk.maker()).into_iter().flatten().flatten();
    all.filter(|e| e.path().is_dir())
        .map(|e| file_name(e.path()))
        .filter(|n| work::is_chat(n))
        .collect()
}

/// What a page can say about a model before opening it.
fn adjustable(desk: &Desk, source: &str, check: bool) -> Res {
    let (ctx, me) = (desk.ctx(), desk.me()?);
    let (made, path, name) = match source.strip_prefix("template:") {
        Some(id) => (json!({"design": {"tool": id}}), Value::Null, Value::Null),
        None => {
            let mut got = origin::locate(&desk.out, source)?;
            (got[0].take(), got[1].take(), got[2].take())
        }
    };
    let why = origin::why_not(ctx, &me, made.as_object(), "file")?;
    let mut out = json!({"adjustable": why.is_none(), "why": why, "name": name});
    if check && why.is_some_and(|w| w != origin::FIXED) {
        let look =
            shape::load(Path::new(&or_text(&path))).and_then(|s| studio3d_shape::sizes(&s, None).map_err(Fail::Value));
        out["rebuild"] = match look {
            Ok(mut r) => r["rebuild"].take(),
            Err(Fail::Value(e)) => {
                // too much detail, or not a solid shape
                json!({"fit": "poor", "percent": null, "says": format!("{}.", list::capital(&e))})
            }
            Err(e) => return Err(e),
        };
    }
    Ok(out)
}

fn attach_sent(r: &Request) -> Res {
    let root = r.desk.maker();
    fs::create_dir_all(&root)?;
    let draft = Draft::new()?;
    let from = draft.join("sent");
    fs::write(&from, &r.body)?;
    attach::keep(&root, &r.file(), &from)
}

/// Brings in a model the person already has, for a page that is about to talk about it.
fn open(desk: &Desk, d: &Value) -> Res {
    let source = or_text(&d["from"]);
    let mut params = d["params"].as_object().cloned().unwrap_or_default();
    if let Some(id) = source.strip_prefix("template:") {
        // a file sent to the app before, by its name
        let t = list::get(desk.ctx(), &desk.me()?, id)?;
        params = super::with_paths(&t, &params, &|n| Ok(json!(desk.uploads.join(file_name(n)))))?;
    } else if !params.is_empty() {
        return no("only a template is opened with settings");
    }
    let there = some(d, "chat");
    let c = there.map_or_else(|| new(desk), |id| chat(desk, id))?;
    match room::by_hand(&c, |w| w.open(&source, &params)) {
        Ok(card) => Ok(json!({"chat": c.chat, "model": card})),
        Err(e) => {
            if there.is_none() {
                fs::remove_dir_all(c.dir()).ok(); // nothing opened, so no empty chat is left behind
            }
            Err(e)
        }
    }
}

fn set_key(ctx: &Ctx, d: &Value) -> Res {
    let service = text(need(d, "service")?);
    let key = or_text(&d["key"]).trim().to_string();
    let start = match service.as_str() {
        "claude" => "sk-ant-",
        "meshy" => "msy_",
        _ => "\0",
    };
    if key.is_ascii() && key.starts_with(start) {
        // a key the service refuses is not saved
        if let Some(why) = some(&keys::test(&service, &key), "refused") {
            return no(why);
        }
    }
    keys::keep(ctx, &service, &key)?;
    keys::status(ctx)
}

/// Uses the service for real, in a way that costs nothing.
fn test_key(ctx: &Ctx, service: &str) -> Res {
    match service {
        "blender" => return Ok(blender::test(ctx)),
        "claude" | "meshy" => {}
        _ => return no("choose claude, meshy or blender"),
    }
    let Some(key) = keys::get(ctx, service)?.filter(|k| !k.is_empty()) else {
        return Ok(json!({"ok": false, "text": "No key yet"}));
    };
    let said = keys::test(service, &key);
    Ok(match some(&said, "refused") {
        Some(why) => json!({"ok": false, "text": why}),
        None => said,
    })
}

fn get(r: &Request, what: &str) -> Res<Reply> {
    let (desk, ctx) = (&r.desk, r.desk.ctx());
    let root = desk.maker();
    match what {
        "status" => keys::status(ctx),
        "models" => Ok(json!({"models": models(desk)})),
        "asks" => asks::pending(&root).map(|a| json!({"asks": a})),
        "adjustable" => adjustable(desk, r.q("from"), !r.q("check").is_empty()),
        "made" => chat(desk, r.q("chat")).map(|c| json!({"events": room::made(&c)})),
        "file" => return file(r),
        _ => gone("not found"),
    }
    .map(Into::into)
}

fn post(r: &Request, what: &str) -> Res {
    let (desk, ctx) = (&r.desk, r.desk.ctx());
    let root = desk.maker();
    if what == "attach" {
        return attach_sent(r);
    }
    let d = r.json()?;
    let on = d["on"] == true;
    let the_chat = || chat(desk, &or_text(need(&d, "chat")?));
    match what {
        "new" => Ok(json!({"chat": new(desk)?.chat})),
        "attach-kept" => {
            fs::create_dir_all(&root)?;
            incoming::have(&root, &or_text(&d["upload"]))
        }
        "answer" => {
            let a = asks::answer(&root, &text(need(&d, "ask")?), d["yes"] == true, true)?;
            Ok(json!({"ask": a["id"], "yes": a["state"] == "yes"}))
        }
        "adjust" => {
            let values = need(&d, "params")?.as_object().cloned().unwrap_or_default();
            room::by_hand(&the_chat()?, |w| w.by_hand(&values))
        }
        "name" => {
            let c = the_chat()?;
            let Some(_turn) = Turn::now(room::turn_of(&c)) else {
                return no("still working on the last message; wait or press stop");
            };
            Ok(json!({"name": Work::with(&c)?.call_it(&or_text(need(&d, "name")?))?["name"]}))
        }
        "open" => open(desk, &d),
        "stop" => {
            room::stop(&the_chat()?)?;
            Ok(json!({"stopped": true}))
        }
        "keys" => set_key(ctx, &d),
        "test" => test_key(ctx, &text(need(&d, "service")?)),
        "blender" => blender::switch(ctx, on),
        "engine" if on => Ok(engines::set_up(ctx, false)),
        "engine" => engines::remove(ctx),
        _ => gone("not found"),
    }
}

// ---- Claude's tools, for the conversation in the web server

/// Runs or takes up a tool, and gives each thing that happens to `each`, until its result. It hears what its person may do until the
/// end, also when nobody listens anymore.
fn follow(desk: &Desk, c: work::Desk, mut ask: Value, spend: &dyn Fn() -> bool, each: &mut dyn FnMut(Value)) -> Res {
    let may = |a: &mut Value| {
        a["may"] = json!(desk.rights());
        a["spend"] = spend().into();
    };
    may(&mut ask);
    let id = room::start(c, &ask)?;
    loop {
        let mut a = json!({"id": id, "seconds": 0.5});
        may(&mut a);
        let e = room::next(&a)?;
        if e["type"] == "result" {
            return Ok(e);
        }
        if !e.is_null() {
            each(e);
        }
    }
}

/// One JSON object per line, as things happen. The tool finishes even if nobody is listening.
fn run_tool(r: &Request) -> Res<Reply> {
    let (d, desk) = (r.json()?, r.desk.clone());
    let c = chat(&desk, &or_text(need(&d, "chat")?))?;
    let call = text(need(&d, "call")?);
    let ask = if d["again"] == true {
        json!({"call": call, "again": true})
    } else {
        let inputs = if d["inputs"].is_object() {
            d["inputs"].clone()
        } else {
            json!({})
        };
        json!({"call": call, "tool": need(&d, "tool")?, "inputs": inputs, "wait": true})
    };
    let (to, from) = mpsc::channel();
    let home = journal::home();
    thread::spawn(move || {
        journal::work_for(home);
        let end = follow(&desk, c, ask, &|| false, &mut |e| {
            to.send(e).ok();
        });
        let end = end.unwrap_or_else(
            |e| json!({"type": "result", "content": [{"type": "text", "text": e.words()}], "error": true}),
        );
        to.send(end).ok();
    });
    let mut over = false;
    let next: Parts = Box::new(move || {
        if over {
            return None;
        }
        let e = match from.recv_timeout(QUIET) {
            Ok(e) => e,
            Err(mpsc::RecvTimeoutError::Timeout) => json!({"type": "waiting"}),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        };
        over = e["type"] == "result";
        Some(format!("{e}\n").into_bytes())
    });
    Ok(Reply::Stream(next, Heads::of("application/x-ndjson")))
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let (method, what) = asked.split_once(" /api/maker/")?;
    let ctx = r.desk.ctx();
    if private {
        return Some(match (method, what) {
            ("GET", "tools") => toolbox(ctx).map(Into::into),
            ("GET", "claude-key") => keys::get(ctx, "claude").map(|k| {
                let k = k.filter(|k| !k.is_empty());
                json!({"key": k, "model": k.as_deref().map(keys::model)}).into()
            }),
            ("GET", "file") => file(r),
            ("POST", "facts") => r.json().and_then(|d| {
                let c = chat(&r.desk, &or_text(need(&d, "chat")?))?;
                let given = studio3d_chat::views::facts(&c, &d["attachments"], &d["at"])?;
                Ok(json!({"text": given}).into())
            }),
            ("POST", "tool") => run_tool(r),
            ("POST", "stop") => post(r, "stop").map(Into::into),
            _ => return None,
        });
    }
    match method {
        "GET" => Some(get(r, what)),
        "POST" => Some(post(r, what).map(Into::into)),
        _ => None,
    }
}

// ---- for agents: the chat's own modeling tools, each with a `project` that keeps one model's versions together

fn project(c: &Call, name: &str) -> Res<Work> {
    Work::with(&chat(&c.desk, name)?)
}

fn facts(c: &Call, w: &Work, info: &Value) -> Res {
    let mut out = info.clone();
    if let Some(o) = out.as_object_mut() {
        o.shift_remove("design");
        o.shift_remove("by_hand");
        o.shift_remove("given");
    }
    let stem = slugify(&or_text(&info["name"]));
    let stem = if stem.is_empty() { "model" } else { &stem };
    let all: Vec<_> = ["model.stl", "model.glb", "color.3mf", "script.py"]
        .map(|n| (n, w.folder(info).join(n), format!("{stem}-{n}")))
        .into();
    out["file"] = w.upload(info)?.into();
    out["links"] = c.links(&all);
    Ok(out)
}

/// The newest version of a project's model, for printing: its file, and its name.
pub fn project_model(c: &Call, name: &str) -> Res<(PathBuf, String)> {
    let w = project(c, name)?;
    let info = w.info(None)?;
    Ok((c.desk.upload_path(&w.upload(&info)?)?, or_text(&info["name"])))
}

fn use_tool(c: &Call, name: &str, a: &Obj) -> Res<Out> {
    let (desk, root) = (&c.desk, c.desk.maker());
    let id = word(a, "project", "");
    if !work::is_chat(&id) {
        return no("unknown chat");
    }
    fs::create_dir_all(root.join(&id))?;
    let d = chat(desk, &id)?;
    let mut inputs = a.clone();
    inputs.shift_remove("project");
    for k in ["file", "attachment"] {
        let Some(v) = inputs.get_mut(k).filter(|v| truthy(v)) else {
            continue;
        };
        let named = text(v);
        let known = named.len() == 12 && named.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !known && !d.dir().join("blender").join(&named).is_file() {
            *v = attach_file(&root, &c.file(&named)?)?["attachment"].take();
        }
    }
    let w = Work::with(&d)?;
    let mark = d.dir().join(MARK);
    if w.versions().is_empty() && !mark.exists() {
        fs::write(mark, json!({"agent": c.who, "at": now()}).to_string())?;
    }
    let end = {
        let _turn = Turn::of(room::turn_of(&d));
        let ask = json!({"tool": name, "inputs": inputs, "wait": false});
        follow(desk, d.clone(), ask, &|| c.may("credits"), &mut drop)?
    };
    for cost in each(&end["spent"]) {
        let cost = or_text(cost);
        c.did(format!(
            "Spent {} on {id}",
            cost.split(" of ").next().unwrap_or_default()
        ));
    }
    let q = &end["ask"];
    if truthy(q) {
        let cost = some(q, "cost").unwrap_or("free");
        return Err(Fail::Denied(format!(
            "The person has to say yes first, at {}: {} ({cost}). Tell them, and once they have, call this again with the same inputs.",
            c.page("/"),
            or_text(&q["text"])
        )));
    }
    if let Some(kind) = some(&end, "kind") {
        return Err(fail(kind, or_text(&end["why"])));
    }
    let as_picture = |b: &Value| {
        if b["type"] == "image" {
            json!({"type": "image", "data": b["source"]["data"], "mimeType": b["source"]["media_type"]})
        } else {
            b.clone()
        }
    };
    let mut out: Vec<Value> = each(&end["value"]).map(as_picture).collect();
    let said = out
        .first()
        .and_then(|b| serde_json::from_str::<Value>(b["text"].as_str()?).ok());
    if let Some(mut said) = said.filter(|s| !s["version"].is_null() && !s["file"].is_null()) {
        // a model: the agent gets the app's name for it, not a path
        let info = w.info(said["version"].as_i64())?;
        for (k, v) in facts(c, &w, &info)?.as_object().into_iter().flatten() {
            said[k] = v.clone();
        }
        if truthy(&end["spent"]) {
            said["spent"] = end["spent"].clone();
        }
        out[0] = words(&said);
    }
    Ok(Out::Blocks(out))
}

fn fail(kind: &str, why: String) -> Fail {
    match kind {
        "value" => Fail::Value(why),
        "missing" => Fail::Missing(why),
        "no file" => Fail::NoFile(why),
        "runtime" => Fail::Runtime(why),
        "printer" => Fail::Printer(why),
        "denied" => Fail::Denied(why),
        _ => Fail::Broken(why),
    }
}

/// A photo or model by its path on this computer.
fn attach_file(root: &Path, path: &Path) -> Res {
    let end = ending(&file_name(path));
    let photo = [".jpg", ".jpeg", ".png", ".webp", ".gif", ".heic", ".heif"];
    if !photo.contains(&end.as_str()) && !studio3d_ready::open::KINDS.contains(&end.as_str()) {
        return no("attach a photo or a 3D file");
    }
    if path.metadata()?.len() > 200 << 20 {
        return no("that file is too big");
    }
    attach::keep(root, &file_name(path), path)
}

fn list_all(c: &Call) -> Res {
    let mut all = vec![];
    for id in projects(&c.desk) {
        let w = project(c, &id)?;
        let versions = w.versions();
        if versions.is_empty() {
            continue;
        }
        let info = w.info(None)?;
        let made = w.path(&info).metadata()?.modified()?.duration_since(UNIX_EPOCH);
        let from = if w.dir.join(MARK).exists() {
            "an agent"
        } else {
            "the app's chat"
        };
        all.push(
            json!({"project": id, "name": info["name"], "versions": versions.len(), "size_mm": info["check"]["size_mm"],
                        "ready": info["check"]["ready"], "made": made.unwrap_or_default().as_secs_f64(), "from": from}),
        );
    }
    let made = |x: &Value| x["made"].as_f64().unwrap_or(0.0);
    all.sort_by(|a, b| made(b).total_cmp(&made(a)));
    Ok(json!({"projects": all}))
}

fn one(c: &Call, id: &str, version: Option<i64>) -> Res<Out> {
    let w = project(c, id)?;
    let info = w.info(version)?;
    let mut out = facts(c, &w, &info)?;
    out["versions"] = json!(w.versions());
    if let Ok(script) = fs::read_to_string(w.folder(&info).join("script.py")) {
        out["script"] = script.into();
    }
    let views = crate::agents::picture(&w.folder(&info).join("views.png"))?;
    Ok(Out::Blocks(vec![words(&out), views]))
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    Some(match name {
        "projects_list" => list_all(c).map(Into::into),
        "project_get" => one(c, &word(a, "project", ""), at(a, "version").as_i64()),
        "modelling_guide" => c.desk.work().and_then(|w| {
            let said = studio3d_chat::tools::guide(&w, &word(a, "engine", ""), at(a, "topic").as_str())?;
            Ok(Value::from(said).into())
        }),
        // agents have fuller tools of their own for the rest of the chat's
        _ => {
            let d = chat_data(c.desk.ctx());
            let has = |d: &Value| each(&d["agents"]).any(|t| t == name);
            match d {
                Ok(d) if has(&d) => use_tool(c, name, a),
                _ => return None,
            }
        }
    })
}
