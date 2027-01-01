//! The library: keep, bring in, tidy, share and use models and templates.
//!
//! Every call is for one person. The store decides what they may see and change; only an admin's extra powers are checked here. A path
//! never comes from a browser, except one inside the connected folders, which `library::inside` checks.

use super::{all_in, library, word};
use crate::{
    A_DAY, Desk, Heads, Parts, Reply, Request, Said,
    agents::{Call, Out, picture, words},
    each, ending, file_name, json_file, plain_file, some,
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek, Write},
    path::Path,
};
use studio3d_designs::{Draft, Me, list, origin, share, taken, templates};
use studio3d_prints::EXTS;
use studio3d_shelf as store;
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, at, or_text, text, truthy},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(format!("the library: {e}"))
}

fn is_admin(desk: &Desk) -> bool {
    desk.may("admin")
}

fn shown(d: &Value) -> Value {
    let a = &d["about"];
    let mut out = json!({});
    for k in [
        "id",
        "kind",
        "name",
        "note",
        "collection",
        "mine",
        "star",
        "hide",
        "size",
        "made",
        "creator",
    ] {
        out[k] = d[k].clone();
    }
    let by = if truthy(&a["creator"]) { &a["creator"] } else { &a["by"] };
    let more = json!({
        "shared": d["visibility"] == "shared", "adjustable": truthy(&a["adjustable"]), "size_mm": a["size_mm"],
        "notes": a.get("notes").cloned().unwrap_or_else(|| json!([])), "type": a["type"], "by": by, "page": a["page"], "licence": a["licence"],
        "seen": d["changed"].as_f64().unwrap_or(0.0) as i64});
    for (k, v) in more.as_object().into_iter().flatten() {
        out[k] = v.clone();
    }
    out
}

fn models(ctx: &Ctx, me: &Me) -> Res<Vec<Value>> {
    let all = store::listing(ctx, &me.id)?;
    Ok(each(&all).filter(|d| d["kind"] == "model").map(shown).collect())
}

// ---- bringing in

/// What someone hears about a file that could not be taken.
fn why(e: &Fail, usual: &str) -> String {
    match e {
        Fail::Value(w) if !w.is_empty() => w.clone(),
        _ => usual.into(),
    }
}

fn ends() -> Vec<&'static str> {
    EXTS.iter().copied().chain([".template", ".zip"]).collect()
}

struct Bring<'a> {
    ctx: &'a Ctx,
    who: Me,
    shared: bool,
    added: Vec<Value>,
    failed: Vec<Value>,
}

impl Bring<'_> {
    fn take(&mut self, path: &Path, called: &str, folder: &str) -> Res<()> {
        if called.to_lowercase().ends_with(".template") {
            let mut r = share::unpack(self.ctx, &self.who, path, self.shared)?;
            for mut x in each(&r["added"]).cloned() {
                x["kind"] = "template".into();
                self.added.push(x);
            }
            if let Value::Array(bad) = r["failed"].take() {
                self.failed.extend(bad);
            }
            return Ok(());
        }
        let ask = json!({"who": self.who.id, "creator": self.who.name, "path": path, "name": taken::title(Path::new(called)),
                         "folder": folder, "shared": self.shared});
        self.added.push(add_model(self.ctx, ask)?);
        Ok(())
    }

    fn one(&mut self, path: &Path, called: &str, folder: &str) {
        if let Err(e) = self.take(path, called, folder) {
            self.failed(called, why(&e, "it can't be read as a model"));
        }
    }

    fn failed(&mut self, called: &str, why: String) {
        self.failed.push(json!({"name": file_name(called), "why": why}));
    }
}

fn add_model(ctx: &Ctx, ask: Value) -> Res {
    let Value::Object(ask) = ask else {
        return Ok(Value::Null);
    };
    taken::add_model(ctx, &ask)
}

/// One file into the library: a model, a template file, or a zip of any of them. A bad one never stops the rest.
fn bring(desk: &Desk, path: &Path, name: &str, folder: &str, shared: bool, who: Option<Me>) -> Res {
    if shared {
        desk.need("share")?;
    }
    let mut b = Bring {
        ctx: desk.ctx(),
        who: who.map_or_else(|| desk.me(), Ok)?,
        shared,
        added: vec![],
        failed: vec![],
    };
    if !name.to_lowercase().ends_with(".zip") {
        b.one(path, name, folder);
    } else if is_template(path)? {
        // a template file that lost its ending on the way
        b.one(path, &format!("{name}.template"), folder);
    } else {
        let inside = taken::models_in(path)?;
        if inside.is_empty() {
            return no("there is no model or template in that zip");
        }
        for n in &inside {
            let d = Draft::new()?;
            match taken::take_out(path, n, &d.0) {
                Ok(p) => {
                    let there = Path::new(n).parent().map(|p| p.to_string_lossy()).unwrap_or_default();
                    let all = [folder, &there].into_iter().filter(|x| !x.is_empty());
                    b.one(&p, n, &all.collect::<Vec<_>>().join("/"));
                }
                Err(e) => b.failed(n, why(&e, "it can't be unpacked")),
            }
        }
    }
    Ok(json!({"added": b.added, "failed": b.failed}))
}

fn is_template(path: &Path) -> Res<bool> {
    let z = ZipArchive::new(File::open(path)?).map_err(|_| Fail::Value("that zip is damaged".into()))?;
    let mut z = z;
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(broken)?;
        if f.name().is_ok_and(|n| n.rsplit('/').next() == Some("template.json")) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// One file from a browser. A page with many sends them one by one, so each has its own progress and its own answer.
fn add(r: &Request) -> Res {
    let (name, ends) = (r.file(), ends());
    if name.starts_with('.') || !ends.iter().any(|e| name.to_lowercase().ends_with(e)) {
        return no(format!("use one of {}", ends.join(", ")));
    }
    let d = Draft::new()?;
    let path = d.join(&format!("file{}", ending(&name)));
    fs::write(&path, &r.body)?;
    bring(&r.desk, &path, &name, r.q("folder"), r.q("shared") == "1", None)
}

/// A print, a design or an uploaded file into the library, with the settings it was made with.
fn keep(desk: &Desk, from: &str, name: Option<&str>) -> Res {
    let got = origin::locate(&desk.out, from)?;
    let (path, me) = (or_text(&got[1]), desk.me()?);
    let source = if from.starts_with("file:") {
        desk.place().source(&file_name(&path))
    } else {
        source_of_print(desk, from)
    };
    let name = name.map_or_else(|| taken::title(Path::new(&or_text(&got[2]))), String::from);
    let ask = json!({"who": me.id, "creator": me.name, "path": path, "name": name, "source": source, "made": got[0]});
    add_model(desk.ctx(), ask)
}

/// Creator and license of the file a print came from, so they are not lost on the way here.
fn source_of_print(desk: &Desk, from: &str) -> Value {
    let job = from.strip_prefix("print:").and_then(|j| desk.job_dir(j).ok());
    let plan = job.and_then(|d| json_file(&d.join("plan.json"))).unwrap_or_default();
    some(&plan, "source").map_or_else(|| json!({}), |s| desk.place().source(s))
}

// ---- tidying and sharing

fn ids(d: &Value) -> Res<Vec<String>> {
    let all: Vec<String> = match &d["ids"] {
        Value::Array(a) => a.iter().map(text).collect(),
        _ => vec![text(&d["id"])],
    };
    if all.is_empty() || all.len() > 1000 {
        return no("pick something first");
    }
    Ok(all)
}

/// The words among these that were given.
fn picked(d: &Value, names: &[&str], fits: fn(&Value) -> bool) -> Value {
    let all = names.iter().filter(|k| fits(&d[**k]));
    Value::Object(all.map(|k| ((*k).to_string(), d[*k].clone())).collect())
}

fn edit(desk: &Desk, d: &Value) -> Res {
    let me = desk.me()?;
    let mut new = picked(d, &["name", "note", "collection"], Value::is_string);
    if let Some(c) = new["collection"].as_str() {
        new["collection"] = taken::collection(c).into();
    }
    for id in ids(d)? {
        store::edit(desk.ctx(), &me.id, &id, &new)?;
    }
    Ok(json!({"ok": true}))
}

/// Pressed by a person only: showing something to others is theirs to decide.
fn show_others(desk: &Desk, d: &Value) -> Res {
    let (ctx, me, on) = (desk.ctx(), desk.me()?, d["on"] == true);
    if on {
        desk.need("share")?; // stopping is always theirs
    }
    let (mut done, mut failed) = (0, vec![]);
    for id in ids(d)? {
        match store::share(ctx, &me.id, &id, on, is_admin(desk)) {
            Ok(_) => done += 1,
            Err(e @ (Fail::Value(_) | Fail::Denied(_))) => {
                let name = store::get(ctx, &me.id, &id, false)?["name"].take();
                failed.push(json!({"name": name, "why": e.words()}));
            }
            Err(e) => return Err(e),
        }
    }
    match failed.first() {
        Some(f) if done == 0 => no(or_text(&f["why"])),
        _ => Ok(json!({"done": done, "failed": failed})),
    }
}

fn delete(desk: &Desk, ids: &[String]) -> Res {
    let (ctx, me, admin) = (desk.ctx(), desk.me()?, is_admin(desk));
    for id in ids {
        // all or nothing, so look first
        if store::get(ctx, &me.id, id, false)?["mine"] != true && !admin {
            return Err(Fail::Denied(
                "only the person who made this can delete it; hide it instead".into(),
            ));
        }
    }
    for id in ids {
        store::delete(ctx, &me.id, id, admin)?;
    }
    Ok(json!({"deleted": ids.len()}))
}

fn mark(desk: &Desk, d: &Value) -> Res {
    let (ctx, me) = (desk.ctx(), desk.me()?);
    let want = picked(d, &["star", "hide"], Value::is_boolean);
    for id in ids(d)? {
        // Bambuly's own templates can be starred and hidden too
        if store::is_id(&id) {
            store::get(ctx, &me.id, &id, false)?;
        } else {
            list::get(ctx, &me, &id)?;
        }
        store::mark(ctx, &me.id, &json!(id), &want["star"], &want["hide"])?;
    }
    Ok(json!({"ok": true}))
}

/// Everything a person owns, or the ones they picked, under the names and folders they know.
fn download(r: &Request) -> Res<Reply> {
    let (ctx, me) = (r.desk.ctx(), r.desk.me()?);
    let ids: Vec<&str> = r.q("ids").split(',').filter(|x| !x.is_empty()).collect();
    let items: Vec<Value> = if ids.is_empty() {
        let all = store::listing(ctx, &me.id)?;
        each(&all).filter(|d| d["mine"] == true).cloned().collect()
    } else {
        let one = |id: &&str| store::get(ctx, &me.id, id, false);
        ids.iter().map(one).collect::<Res<_>>()?
    };
    let draft = Draft::new()?;
    let (path, part) = (draft.join("library.zip"), draft.join("one.template"));
    let mut z = ZipWriter::new(File::create_new(&path)?);
    let how = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    let mut used = HashSet::new();
    for d in &items {
        let (id, model) = (or_text(&d["id"]), d["kind"] == "model");
        let clean: String = or_text(&d["name"])
            .chars()
            .filter(|c| !"\\/:*?\"<>|".contains(*c) && !c.is_control())
            .collect();
        let clean = clean.trim_matches(['.', ' ']);
        let (top, folder) = (if model { "Models" } else { "Templates" }, or_text(&d["collection"]));
        let clean = if clean.is_empty() { &id } else { clean };
        let stem = [top, &folder, clean].into_iter().filter(|x| !x.is_empty());
        let stem = stem.collect::<Vec<_>>().join("/");
        let mut to = stem.clone();
        for n in 2.. {
            if used.insert(to.to_lowercase()) {
                break;
            }
            to = format!("{stem} {n}");
        }
        let from = if model {
            to += &ending(&or_text(&d["file"]));
            store::path(ctx, &me.id, &id)?
        } else if truthy(&d["about"]["script"]) {
            continue;
        } else {
            to += ".template";
            share::pack(ctx, &me, &[id], false, &part)?;
            part.clone()
        };
        z.start_file(to, how).map_err(broken)?;
        std::io::copy(&mut File::open(from)?, &mut z)?;
    }
    let mut f = z.finish().map_err(broken)?;
    f.flush()?;
    drop(f);
    let mut f = File::open(&path)?;
    let size = f.metadata()?.len();
    f.rewind()?;
    let parts: Parts = Box::new(move || {
        let _until_sent = &draft;
        let mut chunk = vec![0; 1 << 20];
        let n = f.read(&mut chunk).ok().filter(|n| *n > 0)?;
        chunk.truncate(n);
        Some(chunk)
    });
    let mut h = Heads::of("application/zip").save("Library.zip");
    h.size = Some(size);
    Ok(Reply::Stream(parts, h))
}

fn file(r: &Request) -> Res<Reply> {
    let (ctx, me) = (r.desk.ctx(), r.desk.me()?);
    let there = store::get(ctx, &me.id, r.q("id"), false).and_then(|d| Ok((d, store::path(ctx, &me.id, r.q("id"))?)));
    let (d, path) = match there {
        Err(Fail::NoFile(_)) => return Ok(crate::not_found()),
        there => there?,
    };
    let h = Heads::of("application/octet-stream");
    let name = plain_file(&or_text(&d["name"])) + &ending(&file_name(&path));
    Ok(Reply::File(
        path,
        if r.query.contains_key("save") { h.save(name) } else { h },
    ))
}

/// One file from a connected folder. The page asks for them one by one, like an upload.
fn from_folder(desk: &Desk, d: &Value) -> Res {
    desk.need("admin")?;
    let (place, path) = (text(&d["place"]), text(&d["path"]));
    let full = library::inside(&place, &path)?;
    let who = some(&d["to"], "id").map(|id| Me {
        id: id.into(),
        name: or_text(&d["to"]["name"]),
    });
    let folder = Path::new(&path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let r = bring(desk, &full, &file_name(&full), &folder, d["shared"] == true, who)?;
    let bad = r["failed"][0]["why"].as_str().filter(|_| r["added"][0].is_null());
    library::took(&desk.app, &place, &path, bad)?;
    Ok(r)
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let what = asked.split_once(" /api/shelf").filter(|_| !private)?;
    let (desk, ctx) = (&r.desk, r.desk.ctx());
    Some(match what {
        ("GET", "") => desk
            .me()
            .and_then(|me| Ok(json!({"models": models(ctx, &me)?, "admin": is_admin(desk)}).into())),
        ("GET", "/picture") => desk.me().and_then(|me| {
            let at = store::folder(ctx, &me.id, r.q("id"), &Value::Null)?;
            let there = at.map(|d| d.join("picture.webp")).filter(|p| p.is_file());
            Ok(there.map_or_else(crate::not_found, |p| {
                Reply::File(p, Heads::of("image/webp").cache(A_DAY))
            }))
        }),
        ("GET", "/file") => file(r),
        ("GET", "/download") => download(r),
        ("GET", "/folder") => desk.need("admin").map(|()| library::waiting(&desk.app).into()),
        ("POST", "/add") => add(r).map(Into::into),
        ("POST", what) => {
            let done = |d: &Value| match what {
                "/folder" => from_folder(desk, d),
                "/keep" => keep(desk, &text(&d["from"]), d["name"].as_str()),
                "/use" => {
                    let file = taken::use_(ctx, &desk.me()?.id, &text(&d["id"]), &desk.uploads)?;
                    Ok(json!({"upload": file}))
                }
                "/edit" => edit(desk, d),
                "/share" => show_others(desk, d),
                "/mark" => mark(desk, d),
                "/copy" => {
                    let me = desk.me()?;
                    taken::copy(ctx, &me.id, &me.name, &text(&d["id"]))
                }
                _ => delete(desk, &ids(d)?),
            };
            const ALL: [&str; 8] = [
                "/folder", "/keep", "/use", "/edit", "/share", "/mark", "/copy", "/delete",
            ];
            if !ALL.contains(&what) {
                return None;
            }
            r.json().and_then(|d| done(&d)).map(Into::into)
        }
        _ => return None,
    })
}

// ---- for agents

fn t_list(desk: &Desk, a: &Obj) -> Res {
    let (query, show) = (word(a, "query", ""), word(a, "show", "all"));
    let fits = |r: &Value| {
        all_in(
            &query,
            &format!("{} {} {}", text(&r["name"]), text(&r["note"]), text(&r["collection"])),
        ) && match show.as_str() {
            "mine" => r["mine"] == true,
            "shared" => r["shared"] == true,
            "starred" => truthy(&r["star"]),
            "hidden" => truthy(&r["hide"]),
            _ => !truthy(&r["hide"]),
        }
    };
    let hits: Vec<Value> = models(desk.ctx(), &desk.me()?)?.into_iter().filter(fits).collect();
    let limit = at(a, "limit").as_u64().unwrap_or(50) as usize;
    let card = |r: &Value| {
        let known = |v: &Value| !v.is_null() && *v != "";
        picked(
            r,
            &[
                "id",
                "name",
                "note",
                "collection",
                "mine",
                "shared",
                "creator",
                "adjustable",
                "size_mm",
                "licence",
            ],
            known,
        )
    };
    Ok(
        json!({"models": hits.iter().take(limit).map(card).collect::<Vec<_>>(), "more": hits.len().saturating_sub(limit)}),
    )
}

fn t_get(c: &Call, id: &str) -> Res<Out> {
    let (ctx, me) = (c.desk.ctx(), c.desk.me()?);
    let d = store::get(ctx, &me.id, id, false)?;
    if d["kind"] != "model" {
        return no("that is a template: read it with design_tool_details and use it with design_make");
    }
    let file = taken::use_(ctx, &me.id, id, &c.desk.uploads)?;
    let mut out = shown(&d);
    out["link"] = c.link(&store::path(ctx, &me.id, id)?, &file).into();
    out["file"] = file.into();
    let mut all = vec![words(&out)];
    let pic = store::folder(ctx, &me.id, id, &Value::Null)?.map(|d| d.join("picture.webp"));
    if let Some(p) = pic.filter(|p| p.is_file()) {
        all.push(picture(&p)?);
    }
    Ok(Out::Blocks(all))
}

fn t_add(c: &Call, a: &Obj) -> Res {
    let (file, print, name) = (at(a, "file"), at(a, "print"), at(a, "name"));
    if file.is_null() == print.is_null() {
        return no("give either file or print");
    }
    let mut r = if truthy(print) {
        keep(&c.desk, &format!("print:{}", text(print)), name.as_str())?
    } else {
        let path = c.file(&or_text(file))?;
        let r = bring(&c.desk, &path, &file_name(&path), "", false, None)?;
        let added: Vec<&Value> = each(&r["added"]).collect();
        let Some(first) = added.first() else {
            return no(or_text(&r["failed"][0]["why"]));
        };
        let mut out = (*first).clone();
        if added.len() > 1 {
            out["also"] = json!(added[1..]);
        }
        if truthy(&r["failed"]) {
            out["failed"] = r["failed"].clone();
        }
        out
    };
    let mut new = json!({"name": name});
    if let Some(c) = at(a, "collection").as_str().filter(|c| !c.is_empty()) {
        new["collection"] = taken::collection(c).into();
    }
    if truthy(name) || new.get("collection").is_some() {
        store::edit(c.desk.ctx(), &c.desk.me()?.id, &text(&r["id"]), &new)?;
        for (k, v) in new.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
            r[k] = v.clone();
        }
    }
    Ok(r)
}

fn t_edit(c: &Call, a: &Obj) -> Res {
    let (ctx, me, id) = (c.desk.ctx(), c.desk.me()?, word(a, "id", ""));
    if truthy(at(a, "share")) {
        return no(format!(
            "only a person can share something with others. They do it at {}",
            c.page("/library")
        ));
    }
    if at(a, "share") == false {
        store::share(ctx, &me.id, &id, false, false)?;
    }
    let mut new = picked(&a.clone().into(), &["name", "note", "collection"], |v| !v.is_null());
    if let Some(c) = new["collection"].as_str() {
        new["collection"] = taken::collection(c).into();
    }
    if ["name", "note", "collection"]
        .iter()
        .any(|k| truthy(&new[*k]) || new[*k] == "")
    {
        store::edit(ctx, &me.id, &id, &new)?;
    }
    let (star, hide) = (at(a, "star"), at(a, "hide"));
    if !star.is_null() || !hide.is_null() {
        store::get(ctx, &me.id, &id, false)?;
        store::mark(ctx, &me.id, &json!(id), star, hide)?;
    }
    Ok(shown(&store::get(ctx, &me.id, &id, false)?))
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let done = match name {
        "library_list" => t_list(&c.desk, a),
        "library_get" => return Some(t_get(c, &word(a, "id", ""))),
        "library_add" => t_add(c, a),
        "library_edit" => t_edit(c, a),
        "library_delete" => delete(&c.desk, &[word(a, "id", "")]),
        _ => return None,
    };
    Some(done.map(Into::into))
}

/// A model someone brought where templates are kept.
pub fn bring_model(desk: &Desk, name: &str, body: &[u8]) -> Res {
    let (d, me) = (Draft::new()?, desk.me()?);
    let path = d.join(&format!("model{}", ending(name)));
    fs::write(&path, body)?;
    let ask = json!({"who": me.id, "creator": me.name, "path": path, "name": taken::title(Path::new(name))});
    Ok(json!({"added": [add_model(desk.ctx(), ask)?], "failed": []}))
}

/// A template file's templates, for a page or an agent.
pub fn bring_templates(desk: &Desk, me: &Me, body: &[u8]) -> Res {
    let d = Draft::new()?;
    let path = d.join("sent.template");
    fs::write(&path, body)?;
    share::unpack(desk.ctx(), me, &path, false)
}

/// Packs templates into one file, and gives back its name and what is in it.
pub fn pack(desk: &Desk, ids: &[String]) -> Res<(String, Vec<u8>)> {
    let (ctx, me, d) = (desk.ctx(), desk.me()?, Draft::new()?);
    let path = d.join("pack");
    let mut all = ids.to_vec();
    if all.is_empty() {
        for t in templates::tools(ctx, &me)? {
            if matches!(templates::folder(ctx, &me, &t.id)?, Some((_, templates::Whose::Mine))) {
                all.push(t.id.clone());
            }
        }
    }
    let name = share::pack(ctx, &me, &all, ids.is_empty(), &path)?;
    Ok((name, fs::read(path)?))
}
