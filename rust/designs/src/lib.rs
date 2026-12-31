//! Designs: the list of what can be made, making one, and the templates and models people keep. Twin of
//! harness/studio3d/tools/core.py, templates/__init__.py, shelf/__init__.py, shelf/carry.py and origin.py.
//!
//! Nothing in a template or a model file from outside is ever run as code. A template with a script can only be made here, from
//! a model in the chat, and runs shut away in a program of its own (script.rs).

mod again;
mod build;
mod carry;
pub mod list;
pub mod make;
pub mod origin;
mod picture;
pub mod script;
pub mod share;
pub mod taken;
pub mod templates;

pub use build::{Built, Said as Made, build, open};
pub use carry::first;
pub use list::tool;
pub use origin::locate;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use studio3d_spools::{
    Ctx, Fail, Res,
    py::{Obj, at, or_text, text, truthy},
};

/// The person something is for: their sign-in id and name.
#[derive(Clone)]
pub struct Me {
    pub id: String,
    pub name: String,
}

fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(format!("the files of a design: {e}"))
}

/// A folder for work in progress. It is gone afterwards, whatever happens.
pub struct Draft(pub PathBuf);

impl Draft {
    pub fn new() -> Res<Self> {
        let d = std::env::temp_dir().join(format!("design-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).map_err(broken)?;
        Ok(Self(d))
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// JSON as the app's files have it, with the letters as they are.
fn spaced(v: &Value, by: &'static str) -> Res<Vec<u8>> {
    use serde::Serialize;
    let mut out = vec![];
    let look = serde_json::ser::PrettyFormatter::with_indent(by.as_bytes());
    v.serialize(&mut serde_json::Serializer::with_formatter(&mut out, look))
        .map_err(broken)?;
    Ok(out)
}

fn json_of(path: &Path) -> Res<Obj> {
    let body = std::fs::read(path).map_err(broken)?;
    serde_json::from_slice(&body).map_err(broken)
}

/// Runs one function by its Python name. None when it is not one of these.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    if !["core.", "templates.", "shelf.", "carry.", "origin.", "script."]
        .iter()
        .any(|p| name.starts_with(p))
    {
        return None;
    }
    let v = |k: &str| at(a, k);
    let word = |k: &str| or_text(v(k));
    let file = |k: &str| PathBuf::from(word(k));
    let some = |k: &str| v(k).as_str().filter(|s| !s.is_empty());
    let none = Obj::new();
    let dict = |k: &str| v(k).as_object().unwrap_or(&none);
    let yes = |k: &str| truthy(v(k));
    let me = || match v("me").as_array().map(Vec::as_slice) {
        Some([id, name]) => Ok(Me {
            id: or_text(id),
            name: or_text(name),
        }),
        _ => carry::first(ctx),
    };
    let done = |r: Res<()>| r.map(|()| Value::Null);
    let said = match name {
        "core.catalog" => me().and_then(|me| list::catalog(ctx, &me)),
        "core.find" => me().and_then(|me| list::find(ctx, &me, &word("query"), some("group")).map(Value::from)),
        "core.make" => me().and_then(|me| {
            let ask = make::Ask {
                tool: some("tool_id"),
                params: dict("params"),
                out: &file("out"),
                name: some("name"),
                change: some("change"),
                look: yes("look"),
            };
            make::make(ctx, &me, &ask)
        }),
        "core.hand_over" => make::hand_over(&file("folder"), &file("uploads")).map(Value::from),
        "templates.folder" => me().and_then(|me| {
            let at = v("tid")
                .as_str()
                .map(|id| templates::folder(ctx, &me, id))
                .transpose()?;
            Ok(at.flatten().map_or(Value::Null, |(d, whose)| json!([d, whose.word()])))
        }),
        "templates.is_shape" => me()
            .and_then(|me| templates::is_shape(ctx, &me, &word("tid")))
            .map(Value::from),
        "templates.save" => me().and_then(|me| templates::save(ctx, &me, a)),
        "templates.details" => me().and_then(|me| templates::details(ctx, &me, &word("tid"))),
        "templates.edit" => me().and_then(|me| templates::edit(ctx, &me, &word("tid"), v("ask"), dict("new"))),
        "templates.delete" => done(me().and_then(|me| templates::delete(ctx, &me, &word("tid")))),
        "templates.marks" => me().and_then(|me| studio3d_shelf::marks(ctx, &me.id)),
        "templates.mark" => me().and_then(|me| templates::mark(ctx, &me, &text(v("tid")), dict("want"))),
        "templates._packed" => me().and_then(|me| {
            let ids: Vec<String> = v("ids").as_array().into_iter().flatten().map(text).collect();
            share::pack(ctx, &me, &ids, yes("all_mine"), &file("to")).map(Value::from)
        }),
        "templates._unpacked" => me().and_then(|me| {
            let who = some("who").map(|id| Me {
                id: id.into(),
                name: word("name"),
            });
            share::unpack(ctx, &who.unwrap_or(me), &file("path"), yes("shared"))
        }),
        "shelf.add_model" => taken::add_model(ctx, a),
        "shelf.models_in" => taken::models_in(&file("path")).map(Value::from),
        "shelf.take_out" => taken::take_out(&file("path"), &word("inside"), &file("folder")).map(|p| json!(p)),
        "shelf.use" => taken::use_(ctx, &word("who"), &word("iid"), &file("uploads")).map(Value::from),
        "shelf.copy" => taken::copy(ctx, &word("who"), &word("creator"), &word("iid")),
        "carry.first" => carry::first(ctx).map(|me| json!([me.id, me.name])),
        "carry.arrive" => done(carry::arrive(
            ctx,
            &word("user"),
            &word("name"),
            &word("home"),
            &file("out"),
        )),
        "script.run" => {
            let seconds = v("seconds").as_f64().unwrap_or(90.0);
            script::run(ctx, &word("script"), v("params"), seconds, 80).map(|m| {
                let parts: Vec<_> = m.parts.iter().map(|(_, color, name)| [color, name]).collect();
                let (closed, wound) = m.shape.closed();
                json!({"faces": m.shape.faces.len(), "volume": m.shape.volume(), "parts": parts, "size": m.shape.size(),
                       "closed": closed && wound})
            })
        }
        "origin.of" => Ok(studio3d_prints::origin::of(&file("path")).map_or(Value::Null, Value::from)),
        "origin.note" => done(origin::note(&file("path"), v("made").as_object())),
        "origin.of_folder" => Ok(origin::of_folder(&file("d")).map_or(Value::Null, Value::from)),
        "origin.why_not" => me()
            .and_then(|me| origin::why_not(ctx, &me, v("made").as_object(), &word("how")))
            .map(Value::from),
        "origin.adjustable" => me()
            .and_then(|me| origin::adjustable(ctx, &me, v("made").as_object().cloned()))
            .map(Value::from),
        "origin.locate" => origin::locate(&file("out"), &text(v("ref"))),
        _ => return None,
    };
    Some(said)
}
