//! Filament: what a person owns, where it is, how much is left, and what the makers sell.
//!
//! The web server's calls reach this through the Rust engine (`web`), the rest of the app through Python (`call`).
//! Both see the same file. The Python version in harness/studio3d/spools is the reference the tests compare against.

pub mod ams;
pub mod catalog;
pub mod journal;
pub mod keep;
pub mod known;
pub mod py;
pub mod store;
mod tags;
pub mod track;

use py::{Obj, at};
use serde_json::{Value, json};
use std::path::PathBuf;

/// Where things are kept.
#[derive(Clone, Debug)]
pub struct Ctx {
    /// the spool file
    pub db: PathBuf,
    /// the person's settings folder
    pub config: PathBuf,
    /// harness/studio3d, which holds the catalog
    pub data: PathBuf,
    /// Bambu Studio's own profiles, where it is installed
    pub bambu: Option<PathBuf>,
    /// what runs a script from the chat
    pub python: Option<PathBuf>,
}

impl Ctx {
    /// {"db": ..., "config": ..., "data": ..., "bambu": ... or null}, as harness/studio3d/spools/rust.py writes it.
    pub fn from_json(v: &Value) -> Option<Self> {
        let path = |k: &str| v[k].as_str().map(PathBuf::from);
        Some(Self {
            db: path("db")?,
            config: path("config")?,
            data: path("data")?,
            bambu: path("bambu"),
            python: path("python"),
        })
    }
}

/// Why something was not done. All but `Broken` are for the person to read.
#[derive(Debug, PartialEq)]
pub enum Fail {
    Value(String),
    Missing(String),
    /// a file that isn't there
    NoFile(String),
    Runtime(String),
    /// the printer, or what we know of it, says no
    Printer(String),
    /// not allowed
    Denied(String),
    Broken(String),
}

impl Fail {
    pub fn words(&self) -> &str {
        match self {
            Self::Value(w)
            | Self::Missing(w)
            | Self::NoFile(w)
            | Self::Runtime(w)
            | Self::Printer(w)
            | Self::Denied(w)
            | Self::Broken(w) => w,
        }
    }
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Self::Broken(e.to_string())
    }
}

impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Self {
        Self::Broken(format!("a data file: {e}"))
    }
}

pub type Res<T = Value> = Result<T, Fail>;

pub fn no<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Value(why.into()))
}

pub fn must<'a>(d: &'a Obj, k: &str) -> Res<&'a Value> {
    d.get(k).ok_or_else(|| Fail::Missing(k.into()))
}

fn without(d: &Obj, keys: &[&str]) -> Obj {
    d.iter()
        .filter(|(k, _)| !keys.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// What the Filament screen reads.
pub fn read(ctx: &Ctx, path: &str) -> Option<Res> {
    match path {
        "/api/spools" => Some(everything(ctx)),
        "/api/spools/catalog" => Some(catalog::open(ctx).map(|c| c.public())),
        _ => None,
    }
}

fn everything(ctx: &Ctx) -> Res {
    let mut all = store::overview(ctx, &Value::Null, &Value::Null, false)?;
    all["questions"] = track::questions(ctx)?;
    all["address"] = json!(tags::link_base(ctx, &Value::Null)?);
    Ok(all)
}

/// The changes the Filament screen makes. None: not one of ours.
pub fn web(ctx: &Ctx, action: &str, d: &Obj) -> Option<Res> {
    Some(match action {
        "list" => {
            store::overview(ctx, at(d, "material"), at(d, "need_g"), py::truthy(at(d, "archived"))).and_then(|mut v| {
                v["questions"] = track::questions(ctx)?;
                Ok(v)
            })
        }
        "get" => must(d, "spool").and_then(|s| store::get(ctx, s)),
        "find" => must(d, "code").and_then(|c| store::find(ctx, c)),
        "place-names" => store::set_place(ctx, at(d, "name"), at(d, "new")),
        "add" => store::add(ctx, d),
        "adopt" => adopt(ctx, d),
        "update" => must(d, "spool").and_then(|s| store::update(ctx, s, &without(d, &["spool"]))),
        "place" => place(ctx, d),
        "take-out" => must(d, "spool").and_then(|s| store::take_out(ctx, s, at(d, "location"))),
        "weigh" => must(d, "spool").and_then(|s| store::weigh(ctx, s, at(d, "scale_g"), at(d, "left_g"))),
        "use" => used(ctx, d),
        "dried" => must(d, "spool").and_then(|s| store::dried(ctx, s)),
        "archive" => must(d, "spool").and_then(|s| store::archive(ctx, s, true)),
        "remove" => must(d, "spool").and_then(|s| store::remove(ctx, s)),
        "count" => must(d, "spool").and_then(|s| store::count(ctx, s, at(d, "sealed"), at(d, "location"))),
        "claim" => must(d, "owed").and_then(|o| store::claim(ctx, o, at(d, "spool"))),
        "restore" => must(d, "spool").and_then(|s| store::archive(ctx, s, false)),
        "tag" => must(d, "spool").and_then(|s| tags::tag(ctx, s, &Value::Null)),
        "print-used" => must(d, "print").and_then(|p| track::answer(ctx, p, at(d, "grams"))),
        "address" => tags::link_base(ctx, at(d, "address")).map(|a| json!({"address": a})),
        _ => return None,
    })
}

fn adopt(ctx: &Ctx, d: &Obj) -> Res {
    let (printer, slot) = (must(d, "printer")?, must(d, "slot")?);
    store::adopt(ctx, printer, slot, &without(d, &["printer", "slot"]))
}

fn place(ctx: &Ctx, d: &Obj) -> Res {
    store::place(ctx, must(d, "spool")?, must(d, "printer")?, must(d, "slot")?)
}

fn used(ctx: &Ctx, d: &Obj) -> Res {
    store::use_(ctx, must(d, "spool")?, must(d, "grams")?, at(d, "job"), at(d, "note"))
}

/// The Python functions by name, with their arguments by name.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Res {
    let empty = Obj::new();
    let dict = |k: &str| at(a, k).as_object().unwrap_or(&empty);
    let v = |k: &str| at(a, k);
    match name {
        "store.get" => store::get(ctx, v("ref")),
        "store.overview" => store::overview(ctx, v("material"), v("need_g"), py::truthy(v("archived"))),
        "store.add" => store::add(ctx, dict("d")),
        "store.places" => store::places(ctx).map(|p| json!(p)),
        "store.set_place" => store::set_place(ctx, v("name"), v("new")),
        "store.find" => store::find(ctx, v("code")),
        "store.update" => store::update(ctx, v("ref"), dict("d")),
        "store.archive" => store::archive(ctx, v("ref"), py::truthy(v("archived"))),
        "store.remove" => store::remove(ctx, v("ref")),
        "store.count" => store::count(ctx, v("ref"), v("sealed"), v("location")),
        "store.claim" => store::claim(ctx, v("owed"), v("spool")),
        "store.weigh" => store::weigh(ctx, v("ref"), v("scale_g"), v("left_g")),
        "store.dried" => store::dried(ctx, v("ref")),
        "store.use" => store::use_(ctx, v("ref"), v("grams"), v("job"), v("note")),
        "store.use_slots" => store::use_slots(ctx, v("printer"), v("job"), v("usage"), v("done"), v("note")),
        "store.in_slots" => store::in_slots(ctx, v("printer")),
        "store.place" => store::place(ctx, v("ref"), v("printer"), v("slot")),
        "store.take_out" => store::take_out(ctx, v("ref"), v("location")),
        "store.adopt" => store::adopt(ctx, v("printer"), v("slot"), dict("d")),
        "store.sync" => store::sync(ctx, v("printer"), dict("report")),
        "store.copy" => {
            let path = |k| py::text(v(k));
            store::copy(path("from").as_ref(), path("to").as_ref()).map(|()| Value::Null)
        }
        "store.meta" => store::meta(ctx, v("k"), v("v")),
        "ams.slots" => ams::slots(dict("report")).map(|s| json!(s)),
        "catalog.public" => catalog::open(ctx).map(|c| c.public()),
        "tags.link_base" => tags::link_base(ctx, v("value")).map(|a| json!(a)),
        "tags.tag" => tags::tag(ctx, v("ref"), v("base")),
        "track.expect" => track::expect(ctx, v("printer"), v("title"), v("usage")),
        "track.observe" => track::observe(ctx, v("printer"), dict("report"), v("active")),
        "track.questions" => track::questions(ctx),
        "track.answer" => track::answer(ctx, v("print_id"), v("grams")),
        _ => Err(Fail::Broken(format!("no filament function is called {name}"))),
    }
}
