//! The build plate: what stands on it, where, how big and in which colors. Twin of harness/studio3d/plate/__init__.py.
//!
//! A plate is plain data in <out>/_plates/<id>/plate.json. Shapes and paint are separate files that never change, named in
//! it. Plate coordinates are mm from the front left corner. Every object stands on the plate; how high that lifts it is
//! worked out. Nothing here ever prints.

mod add;
mod change;
mod files;
mod pages;
mod paint;
mod place;
mod shape;
mod show;
mod store;

pub use store::Desk;

use serde_json::{Value, json};
use std::path::PathBuf;
use store::Plate;
use studio3d_designs::Me;
use studio3d_spools::{
    Ctx, Fail, Res,
    py::{Obj, at, or_text, truthy},
};

fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(format!("the build plate: {e}"))
}

/// Runs one function by its Python name. None when it is not one of these.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let name = name.strip_prefix("plate.")?;
    let v = |k: &str| at(a, k);
    let word = |k: &str| or_text(v(k));
    let desk = || {
        let me = match v("me").as_array().map(Vec::as_slice) {
            Some([id, name]) => Me {
                id: or_text(id),
                name: or_text(name),
            },
            _ => studio3d_designs::first(ctx)?,
        };
        Ok::<_, Fail>(Desk {
            ctx,
            me,
            out: PathBuf::from(word("out")),
        })
    };
    let id = word("id");
    let given = |k: &str| serde_json::from_value::<Plate>(v(k).clone()).map_err(broken);
    let said = |p: Plate| serde_json::to_value(p).map_err(broken);
    let told = |d: &Desk, p: Plate| Ok(pages::told(d, &p, serde_json::to_value(&p).map_err(broken)?));
    let some = |k: &str| v(k).as_str().filter(|s| !s.is_empty());
    let done = match name {
        "every" => desk().map(|d| json!(d.every())),
        "read" => desk().and_then(|d| Ok(pages::told(&d, &d.load(&id)?, d.read(&id)?))),
        "start" => desk().and_then(|d| told(&d, add::start(&d, some("source"), &word("printer"), some("name"))?)),
        "shown" => desk().and_then(|d| told(&d, d.shown(&id)?)),
        "change" => desk().and_then(|d| told(&d, change::change(&d, &id, v("ops"), v("rev"))?)),
        "put" => desk().and_then(|d| change::put(&d, &id, v("rev"), v("new")).and_then(said)),
        "delete" => desk().and_then(|d| d.delete(&id)).map(|()| Value::Null),
        "as_upload" => desk()
            .and_then(|d| show::as_upload(&d, &id, &word("object")))
            .map(Value::from),
        "picture" => desk().and_then(|d| {
            let view = v("view")
                .as_array()
                .map_or(vec![], |a| a.iter().filter_map(Value::as_f64).collect());
            let view = (
                view.first().copied().unwrap_or(-62.0),
                view.get(1).copied().unwrap_or(38.0),
            );
            show::picture(&d, &id, view, truthy(v("close"))).map(|p| json!(p))
        }),
        "_to_slice" => desk().and_then(|d| show::to_slice(&d, &id, v("changes"))),
        "_sliced" => desk().and_then(|d| {
            let p = given("p")?;
            show::sliced(&d, &p, &word("job")).map(|()| Value::Null)
        }),
        _ => return None,
    };
    Some(done)
}
