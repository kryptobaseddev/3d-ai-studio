//! Knows the first account, and carries what people saved before there was a library into it. Twin of shelf/carry.py.

use crate::{Draft, Me, broken, spaced, templates};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
};
use studio3d_prints::json_file;
use studio3d_shelf as shelf;
use studio3d_spools::{
    Ctx, Res,
    py::{Obj, at, or_text, text},
};

/// Owns what the command line saves before anyone has signed in.
const NOBODY_YET: &str = "main";
/// The folders templates were kept in before there was a library.
const OLD: &str = "templates";

type Seen = (PathBuf, String, String, String, PathBuf);
static SEEN: LazyLock<Mutex<HashSet<Seen>>> = LazyLock::new(Mutex::default);

fn fact(ctx: &Ctx, what: &str, set: Option<&str>) -> Res<String> {
    Ok(or_text(&shelf::fact(ctx, &what.into(), &json!(set))?))
}

fn first_id(ctx: &Ctx) -> Res<String> {
    Ok(Some(fact(ctx, "first", None)?)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| NOBODY_YET.into()))
}

/// The first account, for work done on this computer without signing in.
pub fn first(ctx: &Ctx) -> Res<Me> {
    let me = Me {
        id: first_id(ctx)?,
        name: fact(ctx, "first name", None)?,
    };
    old_templates(ctx, &me, &ctx.config.join(OLD))?;
    Ok(me)
}

/// Called for every request, so it is quick when there is nothing to do.
pub fn arrive(ctx: &Ctx, user: &str, name: &str, home: &str, out: &Path) -> Res<()> {
    let key = (
        ctx.config.clone(),
        user.to_string(),
        name.to_string(),
        home.to_string(),
        out.to_path_buf(),
    );
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner); // held, so that only one of them carries
    if seen.contains(&key) {
        return Ok(());
    }
    let main = home == NOBODY_YET;
    if main {
        let was = first_id(ctx)?;
        if was != user {
            // the first sign-in, or a new account after `app reset`
            shelf::rename(ctx, &was, user)?;
            fact(ctx, "first", Some(user))?;
        }
        fact(ctx, "first name", Some(name))?;
    }
    let me = Me {
        id: user.into(),
        name: name.into(),
    };
    let folder = if main {
        ctx.config.join(OLD)
    } else {
        out.join("_templates")
    };
    old_templates(ctx, &me, &folder)?;
    seen.insert(key);
    Ok(())
}

/// Templates used to be folders under their own name. Each becomes an item of its owner's, private until they share it.
fn old_templates(ctx: &Ctx, me: &Me, folder: &Path) -> Res<()> {
    if !folder.is_dir() {
        return Ok(());
    }
    let mut names: Vec<String> = fs::read_dir(folder)
        .map_err(broken)?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort_unstable();
    let mut ids: HashMap<String, Value> = HashMap::new();
    for old in names.iter().filter(|n| !n.starts_with('.')) {
        let from = folder.join(old);
        if !from.join("template.json").is_file() {
            continue;
        }
        let had = shelf::was(ctx, &me.id, &old.as_str().into())?; // stopped halfway the last time
        if !had.is_null() {
            ids.insert(old.clone(), had);
            continue;
        }
        match one(ctx, me, old, &from) {
            Ok(id) => {
                ids.insert(old.clone(), id);
            }
            Err(e) => eprintln!("template {old} stays where it was: {}", e.words()),
        }
    }
    if let Some(m) = json_file(&folder.join("marks.json")) {
        for (k, on) in [
            ("star", [json!(true), Value::Null]),
            ("hide", [Value::Null, json!(true)]),
        ] {
            for i in at(&m, k).as_array().into_iter().flatten().filter_map(Value::as_str) {
                let id = ids.get(i).cloned().unwrap_or_else(|| i.into());
                shelf::mark(ctx, &me.id, &id, &on[0], &on[1])?;
            }
        }
    }
    let name = |n: u32| {
        let mut p = folder.as_os_str().to_owned();
        p.push("-before-library");
        if n > 1 {
            p.push(format!("-{n}"));
        }
        PathBuf::from(p)
    };
    let to = (1..).map(name).find(|p| !p.exists()).unwrap_or_else(|| name(1));
    fs::rename(folder, to).map_err(broken)
}

fn one(ctx: &Ctx, me: &Me, old: &str, from: &Path) -> Res {
    let mut d = crate::json_of(&from.join("template.json"))?;
    let name = d.get("name").map(text);
    let name = name.ok_or_else(|| studio3d_spools::Fail::Missing("name".into()))?;
    let id = shelf::new_id("template");
    let draft = Draft::new()?;
    let v = draft.join("v");
    shelf::files::copy(from, &v).map_err(broken)?;
    d.insert("id".into(), id.clone().into());
    fs::write(v.join("template.json"), spaced(&Value::Object(d.clone()), " ")?).map_err(broken)?;
    let a = json!({"kind": "template", "name": name, "draft": v, "iid": id, "creator": me.name,
                   "about": templates::about(&d), "was": old, "made": at(&d, "made"), "file": "", "sha": ""});
    let none = Obj::new();
    shelf::add(ctx, &me.id, a.as_object().unwrap_or(&none))
}
