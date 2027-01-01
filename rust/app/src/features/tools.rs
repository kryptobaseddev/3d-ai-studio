//! The design tools: a form per tool, a finished model back.

use super::{templates::from, with_paths, word};
use crate::{
    A_DAY, Desk, Heads, Reply, Request, Said,
    agents::{Call, Out, picture, words},
    each, ending, file_name, hex, json_file, kind_of, some,
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, time::UNIX_EPOCH};
use studio3d_designs::{
    list,
    make::{self, Ask, folder_of},
    templates,
};
use studio3d_job::keep_laid;
use studio3d_spools::{
    Res, no,
    py::{Obj, at, or_text, text, truthy},
};

/// What a tool's setting may be, besides a model: those go through /api/upload.
const KINDS: [&str; 4] = ["image", "svg", "logo", "audio"];
/// A font never changes.
const A_MONTH: &str = "private, max-age=2592000";

fn root(desk: &Desk) -> PathBuf {
    desk.out.join("_tools")
}

/// The picture of a tool, or of a template.
fn picture_of(desk: &Desk, id: &str) -> Res<Option<PathBuf>> {
    let ctx = desk.ctx();
    let p = if list::tool(ctx, id)?.is_some() {
        Some(ctx.data.join(format!("tools/data/pictures/{id}.webp")))
    } else {
        templates::folder(ctx, &desk.me()?, id)?.map(|(d, _)| d.join("picture.webp"))
    };
    Ok(p.filter(|p| p.is_file()))
}

fn catalog(desk: &Desk) -> Res {
    let (ctx, me) = (desk.ctx(), desk.me()?);
    let mut c = list::catalog(ctx, &me)?;
    let marks = studio3d_shelf::marks(ctx, &me.id)?;
    let has = |k: &str, id: &str| each(&marks[k]).any(|x| x == id);
    for t in c["tools"].as_array_mut().into_iter().flatten() {
        let id = text(&t["id"]);
        let there = templates::folder(ctx, &me, &id)?;
        let whose = there.as_ref().map_or("app", |(_, w)| from(*w));
        t["mine"] = (whose == "mine").into();
        t["from"] = whose.into();
        if whose != "app" {
            let d = templates::item(ctx, &me, &id)?.unwrap_or_default();
            t["shared"] = (d["visibility"] == "shared").into();
            t["creator"] = d["creator"].clone();
            t["collection"] = d["collection"].clone();
        }
        t["star"] = has("star", &id).into();
        t["hide"] = has("hide", &id).into();
        t["adjustable"] = (!templates::is_shape(ctx, &me, &id)?).into();
        let seen = there.and_then(|(d, _)| {
            let made = d.join("template.json").metadata().ok()?.modified().ok()?;
            made.duration_since(UNIX_EPOCH).ok()
        });
        t["seen"] = seen.map_or(0, |s| s.as_secs()).into();
        t["keywords"] = or_text(&t["keywords"]).split_whitespace().collect::<Vec<_>>().into();
        t["picture"] = picture_of(desk, &id)?.is_some().into();
        for p in t["params"].as_array_mut().into_iter().flatten() {
            if truthy(&p["accept"]) {
                p["accept"] = each(&p["accept"]).map(or_text).collect::<Vec<_>>().join(",").into();
            }
        }
    }
    Ok(c)
}

fn make_one(desk: &Desk, d: &Value) -> Res {
    let (ctx, me) = (desk.ctx(), desk.me()?);
    let t = list::get(ctx, &me, &text(&d["tool"]))?;
    let given = d["params"].as_object().cloned().unwrap_or_default();
    let params = with_paths(&t, &given, &|n| Ok(json!(desk.upload_path(n)?)))?;
    let name: Option<String> = Some(&d["name"])
        .filter(|n| truthy(n) && **n != t.id)
        .map(|n| text(n).chars().take(60).collect());
    let ask = Ask {
        tool: Some(&t.id),
        params: &params,
        out: &root(desk),
        name: name.as_deref(),
        change: None,
        look: truthy(&d["look"]),
    };
    let _turn = desk.turn();
    let mut r = make::make(ctx, &me, &ask)?;
    if truthy(&r["files"]["stl"]) {
        r["upload"] = make::hand_over(&PathBuf::from(or_text(&r["dir"])), &desk.uploads)?.into();
    }
    if let Some(r) = r.as_object_mut() {
        r.shift_remove("dir");
        r.shift_remove("params"); // holds paths on this computer
    }
    if let Some(rows) = r["result"].as_array() {
        let all: Obj = rows.iter().map(|x| (text(&x["label"]), x["value"].clone())).collect();
        r["result"] = all.into();
    }
    Ok(r)
}

/// One of the files a design is made of.
fn file_path(desk: &Desk, name: &str, file: &str) -> Res<PathBuf> {
    let known = [
        "model.stl",
        "model.3mf",
        "model.glb",
        "model.step",
        "preview.png",
        "photo.jpg",
    ]
    .contains(&file);
    let small = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    let piece = file
        .strip_prefix("parts/")
        .and_then(|p| p.strip_suffix(".stl"))
        .is_some_and(|p| {
            let b = p.as_bytes();
            b.len() > 3 && b[..2].iter().all(u8::is_ascii_digit) && b[2] == b'-' && b[3..].iter().all(|b| small(*b))
        });
    if !known && !piece {
        return no("unknown file");
    }
    Ok(folder_of(&root(desk), name)?.join(file))
}

fn file(r: &Request) -> Reply {
    let (name, file) = (r.q("name"), r.q("file"));
    let Some(path) = file_path(&r.desk, name, file).ok().filter(|p| p.is_file()) else {
        return crate::not_found();
    };
    let end = ending(file);
    let show = [".png", ".jpg", ".glb"].contains(&end.as_str()) && !r.query.contains_key("save");
    let h = Heads::of(kind_of(file));
    let as_ = if file.contains('/') {
        format!("{name}-{}", file_name(&path))
    } else {
        format!("{name}{end}")
    };
    Reply::File(path, if show { h } else { h.save(as_) })
}

fn upload(r: &Request) -> Res {
    let name = r.file();
    let name = name.trim_start_matches('.');
    let mut ends: Vec<&str> = vec![];
    for k in KINDS {
        ends.extend(studio3d_tools::forms::endings(k).into_iter().flatten().copied());
    }
    let end = ending(name);
    if !ends.contains(&end.as_str()) {
        return no(format!("use one of {}", ends.join(", ")));
    }
    if r.body.len() > 60 << 20 {
        return no("that file is too big; keep it under 60 MB");
    }
    let stem: String = crate::stem(name).chars().take(60).collect();
    let name = format!("{stem}-{}{}", hex(3), &name[name.len() - end.len()..]); // two photos called IMG_1.jpg must not swap places
    fs::write(r.desk.uploads.join(&name), &r.body)?;
    Ok(json!({"upload": name}))
}

/// Each loose piece can be printed by itself, by this file name.
fn keep_piece(desk: &Desk, design: &str, path: &std::path::Path) -> Res<String> {
    let name = format!("{design}-{}", file_name(path));
    let to = desk.uploads.join(&name);
    fs::copy(path, &to)?;
    keep_laid(&to)?;
    Ok(name)
}

/// Sends one piece of a design to the print screen, for designs too big for one plate.
fn piece(desk: &Desk, d: &Value) -> Res {
    let (name, file) = (text(&d["name"]), text(&d["file"]));
    let path = file_path(desk, &name, &file)?;
    if !file.starts_with("parts/") {
        return no("pick a piece");
    }
    Ok(json!({"upload": keep_piece(desk, &name, &path)?}))
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let what = asked.split_once(" /api/tools").filter(|_| !private)?;
    let desk = &r.desk;
    let show = |p: Option<PathBuf>, kind: &'static str, cache| {
        p.filter(|p| p.is_file())
            .map_or_else(crate::not_found, |p| Reply::File(p, Heads::of(kind).cache(cache)))
    };
    Some(match what {
        ("GET", "") => catalog(desk).map(Into::into),
        ("GET", "/file") => Ok(file(r)),
        ("GET", "/picture") => Ok(show(picture_of(desk, r.q("id")).ok().flatten(), "image/webp", A_DAY)),
        ("GET", "/font") => {
            let id = r.q("id");
            let known = !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
            let p = known.then(|| desk.ctx().data.join(format!("tools/data/fonts/{id}.ttf")));
            Ok(show(p, "font/ttf", A_MONTH))
        }
        ("POST", "/make") => r.json().and_then(|d| make_one(desk, &d)).map(Into::into),
        ("POST", "/piece") => r.json().and_then(|d| piece(desk, &d)).map(Into::into),
        ("POST", "/upload") => upload(r).map(Into::into),
        _ => return None,
    })
}

// ---- for agents

fn t_make(c: &Call, a: &Obj) -> Res<Out> {
    let (desk, a) = (&c.desk, Value::from(a.clone()));
    let (ctx, me, out) = (desk.ctx(), desk.me()?, desk.out.join("_designs"));
    let change = some(&a, "change");
    let tool = match (some(&a, "tool"), change) {
        (Some(t), _) => t.to_string(),
        (None, None) => return no("give tool, or change"),
        (None, Some(old)) => {
            let made = json_file(&folder_of(&out, old)?.join("design.json"));
            made.map_or_else(|| crate::gone("that design can't be read"), |d| Ok(text(&d["tool"])))?
        }
    };
    let given = a["params"].as_object().cloned().unwrap_or_default();
    let params = with_paths(&*list::get(ctx, &me, &tool)?, &given, &|n| Ok(json!(c.file(n)?)))?;
    let ask = Ask {
        tool: Some(&tool),
        params: &params,
        out: &out,
        name: some(&a, "name"),
        change,
        look: false,
    };
    let mut r = {
        let _turn = desk.turn();
        make::make(ctx, &me, &ask)?
    };
    let (dir, files, name) = (PathBuf::from(or_text(&r["dir"])), r["files"].take(), text(&r["name"]));
    if truthy(&files["stl"]) {
        r["file"] = make::hand_over(&dir, &desk.uploads)?.into();
    }
    let all = files.as_object().into_iter().flatten();
    let links: Obj = all
        .filter_map(|(k, v)| {
            let v = v.as_str()?;
            let link = c.link(&dir.join(v), &format!("{name}-{}", file_name(v)));
            Some((k.clone(), link.into()))
        })
        .collect();
    r["links"] = links.into();
    let pieces = each(&files["pieces"]).map(|p| keep_piece(desk, &name, &dir.join(or_text(p))));
    r["pieces"] = pieces.collect::<Res<Vec<_>>>()?.into();
    if let Some(r) = r.as_object_mut() {
        r.retain(|k, v| !["dir", "params", "files"].contains(&k.as_str()) && *v != json!([]));
    }
    let mut blocks = vec![words(&r)];
    for k in ["preview", "photo"] {
        if let Some(p) = some(&files, k) {
            blocks.push(picture(&dir.join(p))?);
        }
    }
    Ok(Out::Blocks(blocks))
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let (ctx, desk) = (c.desk.ctx(), &c.desk);
    let done = match name {
        "design_tools" => desk.me().and_then(|me| {
            let tools = list::find(ctx, &me, &word(a, "query", ""), at(a, "group").as_str())?;
            let groups: Obj = list::GROUPS.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
            Ok(json!({"tools": tools, "groups": groups}))
        }),
        "design_tool_details" => desk
            .me()
            .and_then(|me| Ok(list::get(ctx, &me, &word(a, "id", ""))?.public())),
        "design_make" => return Some(t_make(c, a)),
        _ => return None,
    };
    Some(done.map(Into::into))
}
