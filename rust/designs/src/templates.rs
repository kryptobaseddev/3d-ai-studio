//! Templates: ready-made designs that ship with the app, and the ones people keep. A template is data: saved choices for a built-in tool
//! (`base` and `values`), or a `recipe` of shapes. None of it is ever run as code.
//!
//! The shipped ones are folders in templates/shipped. People's own are items in the library, and their id is random; the name they were
//! once saved under still finds them. The one exception stays on this computer: a model built in the chat here may be kept with its
//! `script`, which runs without files or internet, as it did in the chat. Such a template is never put in a shared file and never accepted
//! from one.

use crate::{
    Draft, Me, broken,
    build::{Built, Said, run},
    json_of,
    list::{self, Kind, Tool, files_of, kind_of, name_of},
    picture, spaced,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};
use studio3d_shelf as shelf;
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, ascii_json, at, or_text, repr, text, truthy},
};

const FORMAT: i64 = 1;
/// A finished 3D file kept as a template.
pub const SHAPE: &str = "any_model";
/// The words on a template, and how long each may be.
const WORDS: [(&str, usize); 5] = [
    ("name", 60),
    ("blurb", 160),
    ("keywords", 300),
    ("author", 60),
    ("licence", 80),
];

#[derive(Clone, Copy, PartialEq)]
pub enum Whose {
    Mine,
    Shared,
    Shipped,
}

impl Whose {
    pub fn word(self) -> &'static str {
        match self {
            Self::Mine => "mine",
            Self::Shared => "shared",
            Self::Shipped => "shipped",
        }
    }
}

// ---- finding them

/// Small letters and digits, with single dashes between them.
fn is_name(id: &str) -> bool {
    let word = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    id.split('-').all(word)
}

fn shipped(ctx: &Ctx) -> PathBuf {
    ctx.data.join("templates").join("shipped")
}

/// The Library's record of a template, by its id or the name it had before there were ids.
pub fn item(ctx: &Ctx, me: &Me, id: &str) -> Res<Option<Value>> {
    let id = if shelf::is_id(id) {
        id.to_string()
    } else {
        or_text(&shelf::was(ctx, &me.id, &id.into())?)
    };
    match shelf::get(ctx, &me.id, &id, false) {
        Ok(d) => Ok(Some(d).filter(|d| d["kind"] == "template")),
        Err(Fail::NoFile(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Where a template's files are, and whose it is. The id can't lead anywhere else.
pub fn folder(ctx: &Ctx, me: &Me, id: &str) -> Res<Option<(PathBuf, Whose)>> {
    if !is_name(id) || id.len() > 60 {
        return Ok(None);
    }
    let d = shipped(ctx).join(id);
    if d.join("template.json").is_file() {
        return Ok(Some((d, Whose::Shipped)));
    }
    let Some(d) = item(ctx, me, id)? else {
        return Ok(None);
    };
    let whose = if d["mine"] == true { Whose::Mine } else { Whose::Shared };
    let at = shelf::folder(ctx, &me.id, &text(&d["id"]), &Value::Null)?;
    Ok(at.map(|at| (at, whose)))
}

/// Every template this person can use.
pub fn tools(ctx: &Ctx, me: &Me) -> Res<Vec<Arc<Tool>>> {
    let names = fs::read_dir(shipped(ctx)).map_err(broken)?.flatten();
    let mut names: Vec<_> = names.map(|e| e.file_name()).collect();
    names.sort_unstable();
    let ours = names.iter().map(|n| shipped(ctx).join(n));
    let mut all: Vec<_> = ours.filter_map(|d| list::in_folder(ctx, &d)).collect();
    let kept = shelf::listing(ctx, &me.id)?;
    for d in kept
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .filter(|d| d["kind"] == "template")
    {
        let at = shelf::files::version(ctx, &text(&d["id"]), d["version"].as_i64().unwrap_or(1));
        all.extend(list::in_folder(ctx, &at));
    }
    Ok(all)
}

pub fn tool(ctx: &Ctx, me: &Me, id: &str) -> Res<Option<Arc<Tool>>> {
    Ok(folder(ctx, me, id)?.and_then(|(at, _)| list::in_folder(ctx, &at)))
}

/// For something made earlier: the template as it is, or the version that has these settings, even if its maker deleted it since.
pub fn fitting(ctx: &Ctx, me: &Me, id: &str, params: &Obj) -> Res<Option<Arc<Tool>>> {
    let t = tool(ctx, me, id)?;
    let kept = if shelf::is_id(id) {
        id.to_string()
    } else {
        or_text(&shelf::was(ctx, &me.id, &id.into())?)
    };
    if kept.is_empty() || t.as_ref().is_some_and(|t| t.takes(params)) {
        return Ok(t);
    }
    for v in shelf::files::versions(ctx, &kept) {
        if let Some(at) = shelf::folder(ctx, &me.id, &kept, &v.into())?
            && let Some(old) = list::in_folder(ctx, &at).filter(|t| t.takes(params))
        {
            return Ok(Some(old));
        }
    }
    Ok(t)
}

pub fn is_shape(ctx: &Ctx, me: &Me, id: &str) -> Res<bool> {
    if id == SHAPE {
        return Ok(true);
    }
    match folder(ctx, me, id)? {
        Some((at, _)) => Ok(json_of(&at.join("template.json"))?
            .get("base")
            .is_some_and(|b| b == SHAPE)),
        None => Ok(false),
    }
}

// ---- checking one

/// Spaces and line ends as single spaces, and no longer than this.
fn tidy(v: &str, most: usize) -> String {
    let space = |c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c);
    let words: Vec<&str> = v.split(space).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(most).collect()
}

/// "files/model.stl": the only place a template's files can be.
pub fn is_file(name: &str) -> bool {
    let fine = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    name.strip_prefix("files/").is_some_and(|n| {
        n.len() <= 81
            && n.bytes().next().is_some_and(fine)
            && n.bytes().all(|b| fine(b) || matches!(b, b'.' | b'_' | b'-'))
    })
}

/// How long it is written with a space after every comma and colon, which the limit was made for.
fn long(v: &Value) -> usize {
    fn gaps(v: &Value) -> usize {
        match v {
            Value::Object(d) => (2 * d.len()).saturating_sub(1) + d.values().map(gaps).sum::<usize>(),
            Value::Array(a) => a.len().saturating_sub(1) + a.iter().map(gaps).sum::<usize>(),
            _ => 0,
        }
    }
    ascii_json(v).len() + gaps(v)
}

/// Tidies a template and proves that it works: every word, sum and shape is read and one design is made. Gives back the
/// clean data and that design. Only a script of our `own` is let through, and only as far as saying so.
pub fn check(ctx: &Ctx, d: &Value, at_: &Path, own: bool) -> Res<(Obj, Option<Built>)> {
    let Some(d) = d
        .as_object()
        .filter(|d| at(d, "format").as_f64() == Some(FORMAT as f64))
    else {
        return no("that template was made for a different version of this app");
    };
    let mut c = Obj::new();
    c.insert("format".into(), FORMAT.into());
    let id = at(d, "id").as_str().filter(|i| is_name(i)).map(String::from);
    let id = id.unwrap_or_else(|| {
        let name = d.get("name").map(text).unwrap_or_default();
        studio3d_job::slugify(&name).chars().take(50).collect()
    });
    c.insert("id".into(), id.into());
    for (k, most) in WORDS {
        let Some(v) = d.get(k).map_or(Some(""), Value::as_str) else {
            return no(format!("the template's {k} must be words"));
        };
        let v = tidy(v, most);
        if !v.is_empty() {
            c.insert(k.into(), v.into());
        }
    }
    if !c.contains_key("name") {
        return no("give the template a name");
    }
    let group = Some(at(d, "group")).filter(|g| list::is_group(g)).cloned();
    c.insert("group".into(), group.unwrap_or_else(|| "home".into()));
    let link = at(d, "source").as_str().filter(|l| l.chars().count() < 500);
    if let Some(link) = link.filter(|l| l.get(..6).is_some_and(|s| s.eq_ignore_ascii_case("https:"))) {
        c.insert("source".into(), link.into());
    }
    if d.contains_key("script") && !own {
        return no("that template runs a script, and this app never takes those from a file");
    }
    if ["recipe", "base", "script"]
        .iter()
        .filter(|k| d.contains_key(**k))
        .count()
        != 1
    {
        return no("a template needs either a recipe or a base");
    }
    if let Some((key, made)) = ["recipe", "script"].iter().find_map(|k| Some((*k, d.get(*k)?))) {
        let none = json!([]);
        let all = d.get("params").unwrap_or(&none);
        let Some(list) = all.as_array().filter(|a| a.len() <= 40) else {
            return no("a template has at most 40 settings");
        };
        let names: Vec<&Value> = list.iter().filter(|p| p.is_object()).map(|p| &p["name"]).collect();
        if (1..names.len()).any(|i| names[..i].contains(&names[i])) {
            return no("two settings have the same name");
        }
        c.insert("params".into(), all.clone());
        c.insert(key.into(), made.clone());
    } else {
        based(ctx, d, at_, &mut c)?;
    }
    if long(&Value::Object(c.clone())) > 256_000 {
        return no("that template is too long");
    }
    let t = list::of(ctx, &c, at_).map_err(|e| match e {
        Fail::Missing(_) => Fail::Value("that template is damaged".into()),
        e => e,
    })?;
    let made = try_out(ctx, &t)?;
    Ok((c, made))
}

/// The choices for a built-in tool, and the files that go with them.
fn based(ctx: &Ctx, d: &Obj, folder: &Path, c: &mut Obj) -> Res<()> {
    let base = at(d, "base")
        .as_str()
        .map(|b| list::tool(ctx, b))
        .transpose()?
        .flatten();
    let Some(base) = base else {
        return no("that template needs a design this app doesn't have; update the app and try again");
    };
    let none = json!({});
    let Some(values) = d.get("values").unwrap_or(&none).as_object() else {
        return no("the template's values are damaged");
    };
    let mut kept = Obj::new();
    for (k, v) in values {
        let Some(p) = base.params.iter().find(|p| name_of(p) == k).filter(|_| !v.is_null()) else {
            continue;
        };
        if let Some(ends) = files_of(p) {
            if !truthy(v) {
                continue;
            }
            let whole = |f: &&str| is_file(f) && ends.iter().any(|e| f.ends_with(e)) && folder.join(f).is_file();
            if v.as_str().filter(whole).is_none() {
                return no(format!(
                    "a file is missing from the template ({})",
                    or_text(at(p, "label"))
                ));
            }
        } else {
            list::value(p, v)?;
        }
        kept.insert(k.clone(), v.clone());
    }
    c.insert("base".into(), base.id.clone().into());
    c.insert("values".into(), kept.into());
    if let Some(ask) = at(d, "ask").as_array() {
        c.insert("ask".into(), among(&base, ask).into());
    }
    Ok(())
}

/// The settings of a tool that are in `ask`, in its own order.
fn among(t: &Tool, ask: &[Value]) -> Vec<Value> {
    let names = t.params.iter().map(name_of);
    names.filter(|n| ask.iter().any(|a| a == n)).map(Value::from).collect()
}

/// One design with its usual settings, unless it needs a file first.
fn try_out(ctx: &Ctx, t: &Tool) -> Res<Option<Built>> {
    let mut all = Obj::new();
    let mut needs_file = false;
    for p in &t.params {
        let label = or_text(at(p, "label"));
        let shows = at(p, "show_if").as_object().into_iter().flatten();
        if shows.into_iter().any(|(k, _)| !t.has(k)) {
            return no(format!("{label} depends on a setting that isn't there"));
        }
        let required = truthy(at(p, "required"));
        let v = if files_of(p).is_some() {
            needs_file |= required;
            Value::Null
        } else {
            // an empty required box would stop the test design, so it is tried with a word in it
            let word = required && kind_of(p) == "text" && !truthy(at(p, "default"));
            list::value(p, &if word { "Abc".into() } else { Value::Null })?
        };
        all.insert(name_of(p).into(), v);
    }
    if needs_file {
        return Ok(None);
    }
    match run(ctx, t, &all)? {
        Said::Answer(..) => Ok(None),
        Said::Model(mut b) => {
            b.settle("that template makes nothing with its usual settings", false)?;
            Ok(Some(b))
        }
    }
}

// ---- keeping them

/// Puts a checked draft in the Library, as a new template or a new version of one. Gives back its id.
pub fn settle(
    ctx: &Ctx,
    me: &Me,
    draft: &Path,
    mut d: Obj,
    made: Option<&Built>,
    change: Option<&str>,
    shared: bool,
) -> Res<String> {
    let id = change.map_or_else(|| shelf::new_id("template"), String::from);
    let was = d.insert("id".into(), id.clone().into());
    if !d.contains_key("made") {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
        d.insert("made".into(), now.into());
    }
    let pic = draft.join("picture.webp");
    if let Some(b) = made.filter(|_| !pic.is_file()) {
        // without a picture it is still a template
        picture::of_parts(&b.parts)
            .and_then(|p| fs::write(&pic, p).map_err(|e| e.to_string()))
            .ok();
    }
    fs::write(draft.join("template.json"), spaced(&d.clone().into(), " ")?).map_err(broken)?;
    let facts = about(&d);
    let mut a = Obj::new();
    let mut put = |k: &str, v: Value| a.insert(k.into(), v);
    put("draft", json!(draft));
    put("name", at(&d, "name").clone());
    if change.is_some() {
        put("about", facts.into());
        shelf::renew(ctx, &me.id, &id, &a)?;
        return Ok(id);
    }
    let allowed = !d.contains_key("script") && facts.get("licence").is_none_or(|l| l["share"] != false);
    for (k, v) in [
        ("kind", json!("template")),
        ("iid", json!(id)),
        ("creator", json!(me.name)),
        ("about", facts.into()),
        ("shared", (shared && allowed).into()),
        ("was", was.unwrap_or_default()),
        ("file", json!("")),
        ("sha", json!("")),
    ] {
        put(k, v);
    }
    shelf::add(ctx, &me.id, &a)?;
    Ok(id)
}

/// What the Library should know of a template without opening it.
pub fn about(d: &Obj) -> Obj {
    let mut out = Obj::new();
    out.insert("script".into(), d.contains_key("script").into());
    for (k, from) in [("creator", "author"), ("page", "source")] {
        if truthy(at(d, from)) {
            out.insert(k.into(), at(d, from).clone());
        }
    }
    if truthy(at(d, "licence")) {
        out.insert("licence".into(), studio3d_find::explain(&text(at(d, "licence"))));
    }
    out
}

/// Keeps a design as a template of their own. `values` may hold file paths; the files are copied in.
pub fn save(ctx: &Ctx, me: &Me, a: &Obj) -> Res {
    let v = |k: &str| at(a, k);
    let mut change = None;
    if truthy(v("change")) {
        let id = text(v("change"));
        if folder(ctx, me, &id)?.is_none_or(|(_, whose)| whose != Whose::Mine) {
            return no("only your own templates can be changed; save it as a new one");
        }
        change = item(ctx, me, &id)?.map(|d| text(&d["id"]));
    }
    let mut d = Obj::new();
    d.insert("format".into(), FORMAT.into());
    for k in ["name", "blurb", "keywords", "source"] {
        d.insert(k.into(), v(k).clone());
    }
    let from = change
        .clone()
        .or_else(|| v("base").as_str().filter(|b| !b.is_empty()).map(String::from));
    d.extend(credit(ctx, me, from.as_deref())?);
    let draft = Draft::new()?;
    let made = ["recipe", "script"].into_iter().find(|k| !v(k).is_null());
    if let Some(key) = made {
        let params = Some(v("params")).filter(|p| truthy(p)).cloned();
        d.insert("params".into(), params.unwrap_or_else(|| json!([])));
        d.insert(key.into(), v(key).clone());
        d.insert("group".into(), v("group").clone());
    } else {
        based_on(ctx, me, a, &draft, &mut d)?;
    }
    let (d, made) = check(ctx, &d.into(), &draft.0, true)?;
    let id = settle(ctx, me, &draft.0, d, made.as_ref(), change.as_deref(), false)?;
    details(ctx, me, &id)
}

/// The part of `save` for a design with a base: a built-in tool, or another template, whose own base is then used.
fn based_on(ctx: &Ctx, me: &Me, a: &Obj, draft: &Draft, d: &mut Obj) -> Res<()> {
    let v = |k: &str| at(a, k);
    let mut t = list::get(ctx, me, &text(v("base")))?;
    let mut values = v("values").as_object().cloned().unwrap_or_default();
    let group = if truthy(v("group")) {
        v("group").clone()
    } else {
        t.group.clone().into()
    };
    d.insert("group".into(), group);
    let ask = v("ask").as_array();
    match &t.clone().kind {
        Kind::Built => {}
        Kind::Recipe(_) | Kind::Script(_) => {
            let (at_, _) = folder(ctx, me, &t.id)?.ok_or_else(|| broken("that template is gone"))?;
            let first = json_of(&at_.join("template.json"))?;
            let mut params = at(&first, "params").clone();
            for p in params
                .as_array_mut()
                .into_iter()
                .flatten()
                .filter_map(Value::as_object_mut)
            {
                let k = name_of(p).to_string();
                if !at(&values, &k).is_null() {
                    p.insert("default".into(), at(&values, &k).clone());
                }
                if let Some(ask) = ask {
                    p.insert("advanced".into(), (!ask.iter().any(|x| *x == k)).into());
                }
            }
            for k in ["recipe", "script"] {
                if let Some(made) = first.get(k) {
                    d.insert(k.into(), made.clone());
                }
            }
            d.insert("params".into(), params);
            return Ok(());
        }
        Kind::Saved(base, files) => {
            for (k, path) in files {
                if !truthy(at(&values, k)) {
                    values.insert(k.clone(), path.to_string_lossy().into());
                }
            }
            t = base.clone();
        }
    }
    let mut kept = Obj::new();
    for p in &t.params {
        let (k, v) = (name_of(p), at(&values, name_of(p)));
        if files_of(p).is_some() && truthy(v) {
            let src = PathBuf::from(text(&list::value(p, v)?));
            let end = src.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            let name = format!("files/{k}.{end}");
            fs::create_dir_all(draft.join("files")).map_err(broken)?;
            fs::copy(&src, draft.join(&name)).map_err(broken)?;
            kept.insert(k.into(), name.into());
        } else if !v.is_null() {
            kept.insert(k.into(), v.clone());
        }
    }
    d.insert("base".into(), t.id.clone().into());
    d.insert("values".into(), kept.into());
    d.insert("ask".into(), v("ask").clone());
    Ok(())
}

/// What a template made from another keeps of it: who made that one, and its license.
fn credit(ctx: &Ctx, me: &Me, id: Option<&str>) -> Res<Obj> {
    let at_ = id.map(|id| folder(ctx, me, id)).transpose()?.flatten();
    let Some((dir, whose)) = at_.filter(|(_, whose)| *whose != Whose::Shipped) else {
        return Ok(Obj::new());
    };
    let first = json_of(&dir.join("template.json"))?;
    let mut maker = at(&first, "author").clone();
    if !truthy(&maker) && whose == Whose::Shared {
        maker = item(ctx, me, id.unwrap_or_default())?.map_or(Value::Null, |d| d["creator"].clone());
    }
    let all = [
        ("author", maker),
        ("licence", at(&first, "licence").clone()),
        ("source", at(&first, "source").clone()),
    ];
    Ok(all
        .into_iter()
        .filter(|(_, v)| truthy(v))
        .map(|(k, v)| (k.into(), v))
        .collect())
}

/// What agents and the command line see.
pub fn details(ctx: &Ctx, me: &Me, id: &str) -> Res {
    let Some((dir, whose)) = folder(ctx, me, id)? else {
        return no(format!("there is no template called {}", repr(&id.into())));
    };
    let id = match whose {
        Whose::Shipped => id.to_string(),
        _ => own_id(ctx, me, id)?,
    };
    let d = json_of(&dir.join("template.json"))?;
    let mut out = json!({"id": id, "kind": whose.word(), "recipe": d.contains_key("recipe"), "shareable": !d.contains_key("script")});
    for k in ["name", "blurb", "group", "keywords", "author", "licence", "source"] {
        out[k] = d.get(k).cloned().unwrap_or_else(|| "".into());
    }
    let count = |k: &str| at(&d, k).as_array().map_or(0, Vec::len);
    out["settings"] = Some(count("params"))
        .filter(|n| *n > 0)
        .unwrap_or_else(|| count("ask"))
        .into();
    Ok(out)
}

fn own_id(ctx: &Ctx, me: &Me, id: &str) -> Res<String> {
    let d = item(ctx, me, id)?;
    d.map(|d| text(&d["id"]))
        .ok_or_else(|| Fail::NoFile("that isn't in the library any more".into()))
}

/// Changes the words on one of their own, or (`ask`) which settings show at the top.
pub fn edit(ctx: &Ctx, me: &Me, id: &str, ask: &Value, new: &Obj) -> Res {
    static ONE: Mutex<()> = Mutex::new(());
    let Some((dir, Whose::Mine)) = folder(ctx, me, id)? else {
        return no("only your own templates can be changed");
    };
    let id = own_id(ctx, me, id)?;
    let path = dir.join("template.json");
    {
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut d = json_of(&path)?;
        for (k, most) in &WORDS[..3] {
            if !at(new, k).is_null() {
                d.insert((*k).into(), tidy(&text(at(new, k)), *most).into());
            }
        }
        if !truthy(at(&d, "name")) {
            return no("give the template a name");
        }
        if list::is_group(at(new, "group")) {
            d.insert("group".into(), at(new, "group").clone());
        }
        if let Some(ask) = ask.as_array() {
            if d.contains_key("base") {
                let t = tool(ctx, me, &id)?.ok_or_else(|| Fail::Value("that template is damaged".into()))?;
                d.insert("ask".into(), among(&t, ask).into());
            } else {
                let mut params = d.get("params").cloned().unwrap_or_else(|| json!([]));
                for p in params
                    .as_array_mut()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object_mut)
                {
                    let shown = ask.iter().any(|a| a == name_of(p));
                    p.insert("advanced".into(), (!shown).into());
                }
                d.insert("params".into(), params);
            }
        }
        let name = at(&d, "name").clone();
        keep::write(&path, spaced(&d.into(), " ")?, 0o644).map_err(broken)?;
        shelf::edit(ctx, &me.id, &id, &json!({"name": name}))?;
    }
    details(ctx, me, &id)
}

pub fn delete(ctx: &Ctx, me: &Me, id: &str) -> Res<()> {
    let Some((_, Whose::Mine)) = folder(ctx, me, id)? else {
        return no("only your own templates can be deleted; hide this one instead");
    };
    shelf::delete(ctx, &me.id, &own_id(ctx, me, id)?, false)
}

/// A person's own star or hidden mark on a design.
pub fn mark(ctx: &Ctx, me: &Me, id: &str, want: &Obj) -> Res {
    let real = item(ctx, me, id)?.map_or_else(|| id.into(), |d| d["id"].clone());
    shelf::mark(ctx, &me.id, &real, at(want, "star"), at(want, "hide"))?;
    shelf::marks(ctx, &me.id)
}
