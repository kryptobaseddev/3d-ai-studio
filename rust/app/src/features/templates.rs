//! Templates: keep, tidy, share and bring in. Making something from one is in tools.rs.

use super::{shelf, with_picture, word};
use crate::{
    Desk, Heads, Reply, Request, Said,
    agents::{Call, Out},
    ending, file_name, json_file, some,
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use studio3d_designs::{
    list,
    templates::{self, Whose},
};
use studio3d_prints::{EXTS, designs::find};
use studio3d_spools::{
    Res, no,
    py::{Obj, at, or_text, text, truthy},
};

/// The settings of a design with every file's name swapped for its path. Pictures in lists stay as they are.
fn paths(desk: &Desk, base: &str, values: &Value, find: &dyn Fn(&str) -> Res<PathBuf>) -> Res<Obj> {
    let t = list::get(desk.ctx(), &desk.me()?, base)?;
    let mut out = values.as_object().cloned().unwrap_or_default();
    for p in t.params.iter().filter(|p| list::files_of(p).is_some()) {
        if let Some(v) = out.get_mut(list::name_of(p)).filter(|v| truthy(v)) {
            *v = json!(find(&text(v))?);
        }
    }
    Ok(out)
}

fn strings(v: &Value) -> Value {
    v.as_array()
        .map_or(Value::Null, |a| a.iter().map(text).collect::<Vec<_>>().into())
}

fn save(desk: &Desk, d: &Value) -> Res {
    let me = desk.me()?;
    let base = list::get(desk.ctx(), &me, &text(&d["tool"]))?.id.clone();
    let values = paths(desk, &base, &d["params"], &|n| desk.upload_path(n))?;
    let ask = json!({"name": or_text(&d["name"]), "base": base, "values": values, "ask": strings(&d["ask"]), "group": d["group"],
                     "blurb": or_text(&d["blurb"]), "keywords": "", "change": d["change"], "source": ""});
    let _turn = desk.turn();
    desk.ask("templates.save", ask)
}

fn bring(desk: &Desk, name: &str, body: &[u8]) -> Res {
    if EXTS.contains(&ending(name).as_str()) {
        return shelf::bring_model(desk, name, body);
    }
    let _turn = desk.turn();
    shelf::bring_templates(desk, &desk.me()?, body)
}

fn edit(desk: &Desk, id: &str, ask: &Value, new: &Value) -> Res {
    let new: Obj = ["name", "blurb", "group", "keywords"]
        .iter()
        .map(|k| ((*k).to_string(), new[*k].clone()))
        .collect();
    templates::edit(desk.ctx(), &desk.me()?, id, ask, &new)
}

fn mark(desk: &Desk, id: &str, star: &Value, hide: &Value) -> Res {
    let me = desk.me()?;
    let id = &list::get(desk.ctx(), &me, id)?.id;
    let mut want = Obj::new();
    for (k, v) in [("star", star), ("hide", hide)] {
        if v.is_boolean() {
            want.insert(k.into(), v.clone());
        }
    }
    templates::mark(desk.ctx(), &me, id, &want)
}

fn delete(desk: &Desk, id: &str) -> Res<()> {
    templates::delete(desk.ctx(), &desk.me()?, id)
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let what = asked.split_once(" /api/templates/").filter(|_| !private)?;
    let desk = &r.desk;
    if what == ("GET", "share") {
        let ids: Vec<String> = r
            .q("ids")
            .split(',')
            .filter(|x| !x.is_empty())
            .map(String::from)
            .collect();
        let packed = shelf::pack(desk, &ids);
        return Some(packed.map(|(name, body)| Reply::Bytes(body, Heads::of("application/zip").save(name))));
    }
    if what == ("POST", "bring") {
        return Some(bring(desk, &r.file(), &r.body).map(Into::into));
    }
    let ("POST", what @ ("save" | "edit" | "mark" | "delete")) = what else {
        return None;
    };
    let done = |d: &Value| match what {
        "save" => save(desk, d),
        "edit" => edit(desk, &text(&d["id"]), &strings(&d["ask"]), d),
        "mark" => mark(desk, &text(&d["id"]), &d["star"], &d["hide"]),
        _ => delete(desk, &text(&d["id"])).map(|()| json!({"ok": true})),
    };
    Some(r.json().and_then(|d| done(&d)).map(Into::into))
}

// ---- for agents

fn t_list(desk: &Desk, query: &str, show: &str) -> Res {
    let (ctx, me) = (desk.ctx(), desk.me()?);
    let marks = studio3d_shelf::marks(ctx, &me.id)?;
    let mut rows = vec![];
    for t in list::every(ctx, &me)? {
        let kind = templates::folder(ctx, &me, &t.id)?.map_or("built-in", |(_, w)| w.word());
        let mut r = json!({"id": t.id, "name": t.name, "blurb": t.blurb, "group": t.group, "kind": kind});
        for k in ["star", "hide"] {
            if crate::each(&marks[k]).any(|x| *x == t.id) {
                r[k] = true.into();
            }
        }
        let fits = match show {
            "all" => true,
            "starred" => r["star"] == true,
            "hidden" => r["hide"] == true,
            kind_ => kind == kind_,
        };
        if fits && super::all_in(query, &format!("{} {} {}", t.name, t.blurb, t.keywords)) {
            rows.push(r);
        }
    }
    Ok(json!({"templates": rows}))
}

fn t_save(c: &Call, a: &Obj) -> Res<Out> {
    let desk = &c.desk;
    let mut a = a.clone();
    let design = a.shift_remove("design").map(|d| or_text(&d)).filter(|d| !d.is_empty());
    let given = [design.is_some(), truthy(at(&a, "base")), truthy(at(&a, "recipe"))];
    if given.iter().filter(|g| **g).count() != 1 {
        return no("give one of design, base or recipe");
    }
    let mut made = Value::Null;
    if let Some(design) = &design {
        let d = json_file(&find(&desk.prints(), design)?.join("design.json"));
        let Some(d) = d else {
            return no(
                "that model was not made with design_make; give its `file` from design_get to template_bring instead",
            );
        };
        a.insert("base".into(), d["tool"].clone());
        made = d;
    }
    if let Some(base) = at(&a, "base").as_str().filter(|b| !b.is_empty()).map(String::from) {
        let values = paths(desk, &base, at(&a, "values"), &|n| c.file(n))?;
        a.insert("values".into(), values.into());
    }
    if design.is_some() {
        let mut values = made["params"].as_object().cloned().unwrap_or_default();
        values.extend(at(&a, "values").as_object().cloned().unwrap_or_default());
        a.insert("values".into(), values.into());
    }
    for k in ["blurb", "keywords", "source"] {
        a.entry(k).or_insert_with(|| "".into());
    }
    let r = {
        let _turn = desk.turn();
        desk.ask("templates.save", a.into())?
    };
    let at = templates::folder(desk.ctx(), &desk.me()?, &text(&r["id"]))?;
    with_picture(&r, at.map(|(d, _)| d.join("picture.webp")).as_deref())
}

fn t_bring(c: &Call, file: &str) -> Res {
    if !file.is_empty() {
        let path = c.file(file)?;
        return bring(&c.desk, &file_name(&path), &fs::read(&path)?);
    }
    if c.local {
        return no("give file, the path of a template file or a model");
    }
    let desk = c.desk.clone();
    let to = c.expect("template", move |n, body| bring(&desk, n, body));
    Ok(
        json!({"send_to": to, "command": format!("curl -T PATH_TO_THE_TEMPLATE_FILE {to}"),
              "next": "The answer says what was added. The address works once, for an hour."}),
    )
}

fn t_share(c: &Call, ids: &Value) -> Res {
    let ids: Vec<String> = crate::each(ids).map(text).collect();
    if ids.is_empty() {
        return no("say which templates");
    }
    let (name, body) = shelf::pack(&c.desk, &ids)?;
    let folder = c.desk.out.join("_shared");
    fs::create_dir_all(&folder)?;
    let name = file_name(name);
    let path = folder.join(&name);
    fs::write(&path, body)?;
    Ok(json!({"link": c.link(&path, &name)}))
}

fn t_edit(c: &Call, a: &Obj) -> Res {
    let (id, all) = (word(a, "id", ""), Value::from(a.clone()));
    let mut out = json!({"changed": id});
    if ["name", "blurb", "group", "keywords"]
        .iter()
        .any(|k| a.contains_key(*k))
    {
        for (k, v) in edit(&c.desk, &id, &Value::Null, &all)?
            .as_object()
            .into_iter()
            .flatten()
        {
            out[k] = v.clone();
        }
    }
    if !all["star"].is_null() || !all["hide"].is_null() {
        out["marks"] = mark(&c.desk, &id, &all["star"], &all["hide"])?;
    }
    Ok(out)
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let id = || word(a, "id", "");
    let done = match name {
        "templates_list" => t_list(&c.desk, &word(a, "query", ""), &word(a, "show", "all")),
        "template_guide" => fs::read_to_string(c.desk.ctx().data.join("templates/GUIDE.md"))
            .map(Value::from)
            .map_err(Into::into),
        "template_save" => return Some(t_save(c, a)),
        "template_edit" => t_edit(c, a),
        "template_bring" => t_bring(c, some(&json!(a), "file").unwrap_or_default()),
        "template_share" => t_share(c, at(a, "ids")),
        "template_delete" => delete(&c.desk, &id()).map(|()| json!({"deleted": id()})),
        _ => return None,
    };
    Some(done.map(Into::into))
}

/// Whose a template is, for the list of tools.
pub fn from(whose: Whose) -> &'static str {
    match whose {
        Whose::Shipped => "app",
        w => w.word(),
    }
}
